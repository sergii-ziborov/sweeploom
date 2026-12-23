//! Shared file selection actions and explicit confirmations.
use crate::app::SweepLoomApp;
use crossbeam_channel::Receiver;
use eframe::egui;
use std::path::{Path, PathBuf};
use sweeploom_core::{Candidate, DeletionStrategy, UserPolicy};
use sweeploom_exec::{TrashTarget, prepare_trash};

#[path = "disk_assessment.rs"]
mod assessment;
pub(crate) use assessment::assessment_panel;
#[cfg(test)]
#[path = "disk_assessment_tests.rs"]
mod assessment_tests;
#[path = "disk_actions_fs.rs"]
mod fs;
pub(crate) use fs::remove_nodes;
use fs::{reveal, trash};
#[path = "disk_delete.rs"]
mod delete;
#[cfg(test)]
#[path = "disk_delete_tests.rs"]
mod delete_tests;
#[path = "disk_delete_ui.rs"]
mod delete_ui;
#[path = "disk_dialog.rs"]
mod dialog;
#[path = "disk_pending.rs"]
mod pending;
#[path = "disk_sizes.rs"]
mod sizes;
use pending::{Outcome, Pending};
use sizes::Sizes;
#[path = "disk_toolbar.rs"]
mod selection;
pub(crate) use selection::toolbar;

#[derive(Default)]
pub(crate) struct DiskActions {
    pending: Option<Pending>,
    trash_rx: Option<Receiver<(Vec<PathBuf>, Vec<String>)>>,
    delete: delete::Job,
    delete_targets: Vec<sweeploom_exec::DeleteTarget>,
    delete_mode: sweeploom_exec::DeleteMode,
}

#[derive(Clone)]
pub(crate) enum PathAction {
    Finder(PathBuf),
    Clean(PathBuf),
    Trash(PathBuf),
    Delete(PathBuf),
}

fn requires_process_evidence(pending: &Pending) -> bool {
    matches!(pending, Pending::Clean(_) | Pending::Trash(_, _))
}

pub(crate) fn can_clean(candidate: &Candidate) -> bool {
    !candidate.safety.is_blocked()
        && candidate.deletion == DeletionStrategy::PermanentGenerated
        && !matches!(
            candidate.user_policy,
            UserPolicy::NeverClean | UserPolicy::Keep | UserPolicy::PinProject
        )
}

pub(crate) fn menu(
    response: &egui::Response,
    path: &Path,
    action: &mut Option<PathAction>,
    trash: bool,
) {
    response.context_menu(|ui| menu_items(ui, path, action, trash));
}

/// The items of [`menu`], for a caller that adds its own to the same menu.
pub(crate) fn menu_items(
    ui: &mut egui::Ui,
    path: &Path,
    action: &mut Option<PathAction>,
    trash: bool,
) {
    if ui.button(crate::platform::reveal_label()).clicked() {
        *action = Some(PathAction::Finder(path.into()));
        ui.close();
    }
    if ui.button("Clean generated files…").clicked() {
        *action = Some(PathAction::Clean(path.into()));
        ui.close();
    }
    if trash && ui.button(crate::platform::move_to_trash_label()).clicked() {
        *action = Some(PathAction::Trash(path.into()));
        ui.close();
    }
    if trash {
        ui.separator();
        if ui.button("Permanently delete…").clicked() {
            *action = Some(PathAction::Delete(path.into()));
            ui.close();
        }
    }
}

impl DiskActions {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some() || self.trash_rx.is_some() || self.delete.busy()
    }

    /// Test hook: a platform-trash move that already finished with these results.
    #[cfg(test)]
    pub(crate) fn finish_trash_for_tests(&mut self, removed: Vec<PathBuf>, errors: Vec<String>) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        tx.send((removed, errors)).unwrap();
        self.trash_rx = Some(rx);
    }

    /// A confirmation dialog is open.
    pub(crate) fn dialog_open(&self) -> bool {
        self.pending.is_some()
    }

    /// Shot tour only: drop an open confirmation before the next shot.
    #[cfg(debug_assertions)]
    pub(crate) fn close(&mut self) {
        self.pending = None;
    }

    /// Shot tour only: show these sizes instead of walking the demo files.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_sizes(&mut self, values: &[u64]) {
        if let Some(Pending::Trash(_, sizes)) = &mut self.pending {
            *sizes = Sizes::known(values.iter().copied());
        }
    }
}

impl SweepLoomApp {
    pub(crate) fn clean_candidates_for(&self, paths: &[PathBuf]) -> Vec<Candidate> {
        let ai = self
            .ai_offers
            .iter()
            .flatten()
            .flat_map(|offer| offer.entries.iter().map(|entry| &entry.candidate));
        selection::top_level(
            self.review
                .iter()
                .map(|row| &row.candidate)
                .chain(ai)
                .filter(|candidate| {
                    can_clean(candidate) && selection::under(&candidate.path, paths)
                })
                .cloned()
                .collect(),
        )
    }

    pub(crate) fn path_action(&mut self, action: PathAction) {
        match action {
            PathAction::Finder(path) => self.reveal_paths(&[path]),
            PathAction::Clean(path) => {
                let found = self.clean_candidates_for(std::slice::from_ref(&path));
                if found.is_empty() {
                    self.action_message = Some(self.nothing_to_clean(&[path]));
                } else {
                    self.request_clean(found);
                }
            }
            PathAction::Trash(path) => self.request_trash(&[path]),
            PathAction::Delete(path) => self.request_delete(&[path]),
        }
    }

    pub(crate) fn reveal_paths(&mut self, paths: &[PathBuf]) {
        self.action_message = Some(match reveal(paths) {
            Ok(()) => format!(
                "Showing {} item(s) in {}.",
                paths.len(),
                crate::platform::file_manager()
            ),
            Err(error) => format!("Could not open file manager: {error}"),
        });
    }

    pub(crate) fn request_clean(&mut self, candidates: Vec<Candidate>) {
        if self.apply_rx.is_some() || self.disk_actions.busy() {
            self.action_message = Some("A cleanup is already running.".into());
            return;
        }
        let candidates: Vec<_> = candidates.into_iter().filter(can_clean).collect();
        if candidates.is_empty() {
            self.action_message = Some(format!(
                "No cleanable generated files selected. Inspect-only data requires an explicit move to the {}; blockers are shown in Safety.",
                crate::platform::trash_name()
            ));
            return;
        }
        self.disk_actions.pending = Some(Pending::Clean(candidates));
    }

    pub(crate) fn request_trash(&mut self, paths: &[PathBuf]) {
        if self.apply_rx.is_some() || self.disk_actions.busy() {
            self.action_message = Some("A cleanup is already running.".into());
            return;
        }
        let mut sorted = paths.to_vec();
        sorted.sort_by_key(|path| path.components().count());
        let mut targets: Vec<TrashTarget> = Vec::new();
        for path in sorted {
            if targets.iter().any(|target| path.starts_with(&target.path)) {
                continue;
            }
            // Manual, recoverable Trash has its own path and live-process checks.
            // A project's Git state only governs generated permanent cleanup.
            match prepare_trash(&path, &self.locations.home) {
                Ok(target) => targets.push(target),
                Err(error) => {
                    self.action_message =
                        Some(format!("{}: {error}", crate::format::short_path(&path)));
                    return;
                }
            }
        }
        if !targets.is_empty() {
            let sizes = Sizes::measure(targets.iter().map(|item| item.path.clone()).collect());
            self.disk_actions.pending = Some(Pending::Trash(targets, sizes));
        }
    }

    pub(crate) fn disk_dialog(&mut self, ctx: &egui::Context) {
        if self.disk_actions.pending.is_none() {
            delete_ui::show(ctx, &mut self.disk_actions.delete);
            return;
        }
        let Some(pending) = &mut self.disk_actions.pending else {
            return;
        };
        let (dialog, measuring) = pending.dialog();
        if measuring {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        let outcome = dialog::show(ctx, &dialog);
        if let Outcome::Mode(mode) = &outcome {
            match pending {
                Pending::Delete { mode: current, .. } | Pending::Unlock { mode: current, .. } => {
                    *current = *mode;
                }
                _ => {}
            }
        }
        let confirm = matches!(outcome, Outcome::Confirm);
        if matches!(outcome, Outcome::Cancel) {
            self.disk_actions.pending = None;
        }
        if confirm && let Some(pending) = self.disk_actions.pending.take() {
            // Clean and Trash revalidate against live processes (D3). Permanent
            // deletion asks Restart Manager only when Windows reports a lock.
            let processes = if requires_process_evidence(&pending) {
                let Some(processes) = crate::rewind::live_processes(self) else {
                    self.action_message =
                        Some("Process evidence is unavailable. Refresh and try again.".into());
                    return;
                };
                processes
            } else {
                Vec::new()
            };
            match pending {
                Pending::Clean(items) => {
                    self.native_cleanup.cleaned =
                        items.iter().map(|item| item.path.clone()).collect();
                    self.action_message = Some("Revalidating generated cleanup…".into());
                    self.apply_rx = Some(crate::scan_job::spawn_apply(items, processes));
                }
                Pending::Trash(items, _) => {
                    let (tx, rx) = crossbeam_channel::bounded(1);
                    let home = self.locations.home.clone();
                    self.disk_actions.trash_rx = Some(rx);
                    self.action_message = Some(format!(
                        "Moving selected items to the {}…",
                        crate::platform::trash_name()
                    ));
                    std::thread::spawn(move || {
                        let result = trash(&items, &home, &processes);
                        let _ = tx.send(result);
                    });
                }
                Pending::Delete { targets, mode, .. } => self.start_delete(targets, mode),
                Pending::Unlock {
                    targets,
                    lockers,
                    mode,
                    ..
                } => self.start_unlock(targets, lockers, mode),
            }
        }
    }

    pub(crate) fn poll_trash(&mut self) {
        let Some(rx) = &self.disk_actions.trash_rx else {
            return;
        };
        let Ok((removed, errors)) = rx.try_recv() else {
            return;
        };
        self.disk_actions.trash_rx = None;
        self.apply_removed_paths(&removed);
        self.action_message = Some(format!(
            "Moved {} item(s) to the {}. {}",
            removed.len(),
            crate::platform::trash_name(),
            errors.join("\n")
        ));
    }
}
