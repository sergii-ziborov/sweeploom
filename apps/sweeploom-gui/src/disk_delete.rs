//! Permanent-deletion jobs, exact-locker escalation and shared screen updates.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use eframe::egui;
use sweeploom_exec::{
    DeleteMode, DeleteProgress, DeleteResult, DeleteTarget, ProcessLock, delete_permanent,
    locking_processes, prepare_delete, retry_permanent,
};
use sweeploom_platform::ProcessControlBackend;
use sweeploom_process::SysinfoProcessControl;

use super::pending::Pending;
use crate::app::SweepLoomApp;

pub(super) enum Event {
    Progress(DeleteProgress),
    Finished(DeleteResult),
    Locked(DeleteResult, Result<Vec<ProcessLock>, String>),
    StopFailed(String),
}

#[derive(Default)]
pub(super) struct Job {
    pub(super) rx: Option<Receiver<Event>>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) progress: Option<DeleteProgress>,
}

impl Job {
    pub(super) fn busy(&self) -> bool {
        self.rx.is_some()
    }
}

impl SweepLoomApp {
    pub(crate) fn request_delete(&mut self, paths: &[PathBuf]) {
        if self.apply_rx.is_some() || self.disk_actions.busy() {
            self.action_message = Some("A cleanup or deletion is already running.".into());
            return;
        }
        let mut sorted = paths.to_vec();
        sorted.sort_by_key(|path| path.components().count());
        let mut targets: Vec<DeleteTarget> = Vec::new();
        let mut notes = Vec::new();
        for path in sorted {
            if targets.iter().any(|target| path.starts_with(&target.path)) {
                continue;
            }
            match prepare_delete(&path, &self.locations.home) {
                Ok(target) => targets.push(target),
                Err(error) => notes.push(format!(
                    "Skipped {}: {error}",
                    crate::format::short_path(&path)
                )),
            }
        }
        if targets.is_empty() {
            self.action_message = (!notes.is_empty()).then(|| notes.join("\n"));
            return;
        }
        let sizes = super::sizes::Sizes::measure(
            targets.iter().map(|target| target.path.clone()).collect(),
        );
        self.disk_actions.pending = Some(Pending::Delete {
            targets,
            sizes,
            mode: DeleteMode::Standard,
            notes,
        });
    }

    pub(super) fn start_delete(&mut self, targets: Vec<DeleteTarget>, mode: DeleteMode) {
        spawn(self, targets, mode, false, None);
        self.action_message = Some("Deleting selected items…".into());
    }

    pub(super) fn start_unlock(
        &mut self,
        targets: Vec<DeleteTarget>,
        lockers: Vec<ProcessLock>,
        mode: DeleteMode,
    ) {
        spawn(self, targets, mode, true, Some(lockers));
        self.action_message = Some("Stopping confirmed processes, then retrying…".into());
    }

    pub(crate) fn poll_delete(&mut self, ctx: &egui::Context) {
        if !self.disk_actions.delete.busy() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(80));
        let mut events = Vec::new();
        if let Some(rx) = &self.disk_actions.delete.rx {
            for event in rx.try_iter().take(64) {
                events.push(event);
            }
        }
        for event in events {
            match event {
                Event::Progress(progress) => self.disk_actions.delete.progress = Some(progress),
                Event::Finished(result) => self.finish_delete(result),
                Event::Locked(result, lockers) => self.offer_unlock(result, lockers),
                Event::StopFailed(error) => {
                    self.disk_actions.delete.rx = None;
                    self.action_message = Some(format!("Deletion stopped: {error}"));
                }
            }
        }
    }

    fn finish_delete(&mut self, result: DeleteResult) {
        self.disk_actions.delete.rx = None;
        self.apply_removed_paths(&result.removed);
        self.action_message = Some(result_message(&result));
    }

    fn offer_unlock(&mut self, result: DeleteResult, lockers: Result<Vec<ProcessLock>, String>) {
        self.disk_actions.delete.rx = None;
        self.apply_removed_paths(&result.removed);
        let failed: Vec<PathBuf> = result
            .failures
            .iter()
            .filter(|failure| failure.locked)
            .map(|failure| failure.path.clone())
            .collect();
        let Ok(lockers) = lockers else {
            self.action_message = Some(result_message(&result));
            return;
        };
        if lockers.is_empty() {
            self.action_message = Some(result_message(&result));
            return;
        }
        let targets = self
            .disk_actions
            .delete_targets
            .iter()
            .filter(|target| failed.iter().any(|path| path.starts_with(&target.path)))
            .cloned()
            .collect::<Vec<_>>();
        let notes = result
            .failures
            .iter()
            .filter(|failure| !failure.locked)
            .map(|failure| format!("{}: {}", failure.path.display(), failure.message))
            .collect();
        self.disk_actions.pending = Some(Pending::Unlock {
            targets,
            lockers,
            mode: self.disk_actions.delete_mode,
            notes,
        });
    }

    pub(crate) fn apply_removed_paths(&mut self, removed: &[PathBuf]) {
        if removed.is_empty() {
            return;
        }
        self.project_sizes.invalidate();
        self.review.retain(|row| {
            !removed
                .iter()
                .any(|path| row.candidate.path.starts_with(path))
        });
        self.project_cards
            .retain(|card| !removed.iter().any(|path| card.path.starts_with(path)));
        self.project_roots
            .retain(|root| !removed.iter().any(|path| root.starts_with(path)));
        self.selected_explorer.clear();
        self.selected_projects.clear();
        if let Some(report) = &mut self.inventory {
            super::fs::remove_nodes(&mut report.tree, removed);
        }
        for offer in self.ai_offers.iter_mut().flatten() {
            offer.entries.retain(|entry| {
                !removed
                    .iter()
                    .any(|path| entry.candidate.path.starts_with(path))
            });
        }
        self.disks.ui.after_delete(removed);
        self.inventory_at = Some(crate::scan_history::now_ms());
        self.run_ai_listing();
    }
}

fn spawn(
    app: &mut SweepLoomApp,
    targets: Vec<DeleteTarget>,
    mode: DeleteMode,
    retry: bool,
    lockers: Option<Vec<ProcessLock>>,
) {
    let (tx, rx) = crossbeam_channel::unbounded();
    let home = app.locations.home.clone();
    let cancel = Arc::clone(&app.disk_actions.delete.cancel);
    cancel.store(false, Ordering::Relaxed);
    app.disk_actions.delete.rx = Some(rx);
    app.disk_actions.delete.progress = None;
    app.disk_actions.delete_targets = targets.clone();
    app.disk_actions.delete_mode = mode;
    std::thread::spawn(move || {
        if let Some(lockers) = lockers
            && let Err(error) = stop_lockers(&lockers, &cancel)
        {
            let _ = tx.send(Event::StopFailed(error));
            return;
        }
        let progress = |update| {
            let _ = tx.send(Event::Progress(update));
        };
        let result = if retry {
            retry_permanent(&targets, &home, mode, &cancel, progress)
        } else {
            delete_permanent(&targets, &home, mode, &cancel, progress)
        };
        let locked: Vec<PathBuf> = result
            .failures
            .iter()
            .filter(|failure| failure.locked)
            .map(|failure| failure.path.clone())
            .collect();
        if !retry && !locked.is_empty() {
            let lockers = locking_processes(&locked);
            let _ = tx.send(Event::Locked(result, lockers));
        } else {
            let _ = tx.send(Event::Finished(result));
        }
    });
}

fn stop_lockers(lockers: &[ProcessLock], cancel: &AtomicBool) -> Result<(), String> {
    let control = SysinfoProcessControl::new();
    for lock in lockers {
        if lock.key.pid == std::process::id() {
            return Err("Refusing to terminate SweepLoom.".into());
        }
        let outcome = if control.capabilities().graceful_stop {
            control.request_graceful_stop(lock.key)
        } else {
            control.terminate(lock.key)
        };
        if let Err(error) = outcome
            && !error.to_string().contains("no longer exists")
        {
            return Err(format!("{} (PID {}): {error}", lock.name, lock.key.pid));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err(
                "Cancelled after processes were signalled; no deletion was retried.".into(),
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for lock in lockers {
        if let Err(error) = control.force_kill(lock.key)
            && !error.to_string().contains("no longer exists")
        {
            return Err(format!("{} (PID {}): {error}", lock.name, lock.key.pid));
        }
    }
    Ok(())
}

pub(super) fn result_message(result: &DeleteResult) -> String {
    let mut lines = vec![format!(
        "Deleted {} item(s), {} entries. {} failed.{}",
        result.removed.len(),
        result.deleted_entries,
        result.failures.len(),
        if result.cancelled {
            " Cancelled: partial result."
        } else {
            ""
        }
    )];
    lines.extend(
        result
            .failures
            .iter()
            .map(|failure| format!("{}: {}", failure.path.display(), failure.message)),
    );
    lines.join("\n")
}
