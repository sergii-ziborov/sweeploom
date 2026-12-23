//! Starting, polling and finishing the Explorer walk from the window.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{STOPPED, ScanMsg, merge, spawn, spawn_ai};
use crate::app::SweepLoomApp;

impl SweepLoomApp {
    /// Walk `scan_root`. Rescanning the shown root keeps its tree, expansion and
    /// selection on screen until the new tree replaces them.
    pub(crate) fn run_scan(&mut self) {
        if self.scan_rx.is_some() {
            return;
        }
        let root = PathBuf::from(self.scan_root.trim());
        if crate::edition::STORE
            && (root.as_os_str().is_empty() || !crate::folder_access::allowed(&root))
        {
            self.inventory_error = Some(format!(
                "SweepLoom can only scan folders you granted. Choose one with “Choose folder…” or in Settings → Folder access. ({})",
                crate::format::short_path(&root)
            ));
            return;
        }
        // The tree on screen stays until the new one replaces it, so a stopped or failed walk
        // leaves the last scan to look at.
        let stop = Arc::new(AtomicBool::new(false));
        self.scan_stop = Some(Arc::clone(&stop));
        self.scanning = true;
        self.scan_entries = 0;
        self.scan_bytes = 0;
        self.scan_hint.clear();
        self.inventory_error = None;
        self.action_message = Some(format!("Scanning {}…", crate::format::short_path(&root)));
        self.scan_rx = Some(spawn(root, stop));
    }

    /// Ask the running walk to stop. Its result is dropped.
    pub(crate) fn stop_scan(&mut self) {
        if let Some(stop) = &self.scan_stop {
            stop.store(true, Ordering::Relaxed);
            self.action_message = Some("Stopping the scan…".to_owned());
        }
    }

    /// Re-size AI stores. Earlier offers stay visible until the new listing lands.
    pub(crate) fn run_ai_listing(&mut self) {
        if self.ai_listing {
            return;
        }
        self.ai_listing = true;
        self.action_message = Some("Sizing AI stores…".to_owned());
        self.ai_rx = Some(spawn_ai(self.locations.clone()));
    }

    /// `fast` keeps this frame short so a click can land while a scan is in flight.
    pub(crate) fn poll_disk(&mut self, fast: bool) -> bool {
        let (rows, samples) = if fast {
            (48, 200)
        } else {
            (usize::MAX, usize::MAX)
        };
        take_scan(self);
        merge::take_ai(self);
        let rows_left = merge::take_rebuild(self, rows);
        merge::take_apply_job(self);
        let history_left = self.scan_history.drain_explorer(samples);
        // The chips' matches follow the saved scan; this reads nothing from the disk.
        self.ensure_index();
        rows_left || history_left
    }
}

fn take_scan(app: &mut SweepLoomApp) {
    let Some(rx) = app.scan_rx.clone() else {
        return;
    };
    let mut latest_tick = None;
    while let Ok(message) = rx.try_recv() {
        match message {
            ScanMsg::Progress(tick) => latest_tick = Some(tick),
            ScanMsg::Tree(report) => {
                latest_tick = None;
                merge::apply_tree(app, report);
            }
            ScanMsg::History(fold) => app.scan_history.queue_explorer(fold),
            ScanMsg::Facts(facts) => app.scan_history.queue_projects(*facts),
            ScanMsg::Finished(outcome) => {
                latest_tick = None;
                apply_finished(app, outcome);
                break;
            }
        }
    }
    if let Some(tick) = latest_tick {
        merge::apply_tick(app, tick);
    }
}

fn apply_finished(app: &mut SweepLoomApp, outcome: Result<(), String>) {
    app.scan_rx = None;
    app.scan_stop = None;
    app.scanning = false;
    match outcome {
        Ok(()) => app.inventory_error = None,
        Err(error) if error == STOPPED => {
            // A preview streamed for a first scan is not a scan: only a finished tree stays.
            if app.inventory_at.is_none() {
                app.inventory = None;
            }
            app.inventory_error = None;
            app.action_message = Some(match app.inventory_at {
                Some(at) => format!(
                    "Scan stopped. Showing the saved scan from {}.",
                    crate::scan_history::timestamp(at)
                ),
                None => "Scan stopped.".to_owned(),
            });
        }
        Err(error) => app.inventory_error = Some(error),
    }
}
