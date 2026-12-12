//! Drive Sync, key drives and lock on removal: the GUI side. Frozen signatures (Vault P0).
//!
//! Package B3 owns this module's body: the settings, the worker (plans, runs, previews) and the
//! views. Package B2 adds the thread side (hub, guard, state, locker) and feeds it through
//! [`Drives::apply_hub_rows`], [`Drives::set_windows_locked`] and [`Drives::push_vault_signal`].
//! Until then no device is listened to and nothing locks: this module never calls
//! `lock_workstation`.
#![allow(dead_code)]

// Package B2: the thread side (no egui types). B3 wires `hub::Hub` into `Drives` below.
mod autostart_rule;
mod backend;
mod fs_win;
mod guard;
mod guard_config;
mod guard_ident;
mod guard_lock;
mod guard_run;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod guard_tests_hub;
#[cfg(test)]
mod guard_tests_lock;
#[cfg(test)]
mod guard_tests_run;
mod hub;
mod lock_rule;
mod locker;
#[cfg(test)]
mod locker_tests;
#[cfg(test)]
mod never_lock_tests;
mod state;
#[cfg(test)]
mod state_tests;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use sweeploom_drivesync::{DriveConfig, DriveSyncConfig, Job, Plan, Source};
use sweeploom_platform::UserLocations;

use crate::app::SweepLoomApp;
use crate::prefs::Prefs;
use crate::widgets::fit::Tier;

mod acts;
mod config_io;
mod config_rules;
mod editor_model;
mod flow;
mod opts;
mod rows;
mod scroll;
mod settings;
mod types;
mod ui_drive;
mod ui_editor;
mod ui_jobs;
mod ui_modal;
mod ui_parts;
mod ui_preview;
mod ui_report;
mod ui_slot;
mod ui_state;
mod ui_tab;
mod worker;

#[cfg(any(test, debug_assertions))]
mod fake;
#[cfg(test)]
mod tests_editor;
#[cfg(test)]
mod tests_files;
#[cfg(test)]
mod tests_flow;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_modals;
#[cfg(test)]
mod tests_run;
#[cfg(test)]
mod tests_state;
#[cfg(test)]
mod tests_sync;

#[cfg(debug_assertions)]
pub(crate) use fake::{Scene, ShotDialog};

#[cfg(debug_assertions)]
pub(crate) use types::FakeDrive;
pub(super) use types::Note;
pub(crate) use types::{DriveId, DriveRow, RowState, VaultSignal};

use config_io::{Log, Paths};
use opts::{Opts, real_vault_file};
use ui_tab::UiState;
use worker::Worker;

/// Device listening, jobs and the guard.
pub(crate) struct Drives {
    inert: bool,
    paths: Option<Paths>,
    cfg: DriveSyncConfig,
    damaged: bool,
    guids: BTreeMap<String, String>,
    hub: Vec<DriveRow>,
    fake: Option<Vec<DriveRow>>,
    windows_locked: bool,
    signals: Vec<VaultSignal>,
    worker: Worker,
    ui: UiState,
    notes: HashMap<String, Note>,
    held: HashMap<String, Vec<(Job, Plan)>>,
    opts: Opts,
    log: Log,
    unverified: Arc<AtomicBool>,
    vault_file: Box<dyn Fn() -> Option<PathBuf>>,
    autostart: Option<bool>,
}

impl Drives {
    fn blank(inert: bool) -> Self {
        let unverified = Arc::new(AtomicBool::new(false));
        Self {
            inert,
            paths: None,
            cfg: DriveSyncConfig::default(),
            damaged: false,
            guids: BTreeMap::new(),
            hub: Vec::new(),
            fake: None,
            windows_locked: false,
            signals: Vec::new(),
            worker: Worker::new(flow::vault_hook(unverified.clone())),
            ui: UiState::default(),
            notes: HashMap::new(),
            held: HashMap::new(),
            opts: Opts::default(),
            log: Log::default(),
            unverified,
            vault_file: Box::new(real_vault_file),
            autostart: inert.then_some(false),
        }
    }

    /// The real hub: reads `drive-sync.json` and starts nothing until a run is asked for.
    pub(crate) fn new(locations: &UserLocations, prefs: &Prefs, fake: bool) -> Self {
        let mut drives = Self::blank(true);
        if fake {
            return drives;
        }
        let local = locations.cache.as_ref().map_or_else(
            || locations.app_data.clone(),
            |cache| cache.join("sweeploom"),
        );
        let paths = Paths::new(&locations.app_data, &local);
        let loaded = config_io::load(&paths.config);
        drives.inert = false;
        drives.autostart = None;
        drives.cfg = loaded.config;
        drives.damaged = loaded.damaged;
        drives.guids = config_io::load_guids(&paths.local);
        for drive in &drives.cfg.drives {
            let last = config_io::load_last(&paths.last, &drive.id);
            drives.ui.last.insert(drive.id.clone(), last);
        }
        drives.log = Log::new(Some(paths.log.clone()));
        drives.opts = Opts::of(prefs);
        drives.paths = Some(paths);
        drives
    }

    /// No threads, no devices: tests and the Mac App Store edition.
    pub(crate) fn inert() -> Self {
        Self::blank(true)
    }

    /// Runs every frame, including while hidden in the tray.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, prefs: &Prefs) {
        if self.inert {
            return;
        }
        self.opts = Opts::of(prefs);
        for msg in self.worker.poll() {
            flow::on_msg(self, ctx, msg);
        }
        self.worker.pump(ctx);
        if self.worker.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// Every configured drive.
    pub(crate) fn rows(&self) -> Vec<DriveRow> {
        if let Some(fake) = &self.fake {
            return fake.clone();
        }
        self.cfg
            .drives
            .iter()
            .map(|drive| flow::row_of(self, drive))
            .collect()
    }

    /// Sync one drive, or every connected drive when `id` is `None`.
    pub(crate) fn sync_now(&mut self, id: Option<&DriveId>) {
        match id {
            Some(id) => flow::request_sync(self, &id.0, true, false),
            None => {
                let ids: Vec<String> = self
                    .rows()
                    .into_iter()
                    .filter(|row| row.present)
                    .map(|row| row.id.0)
                    .collect();
                for id in ids {
                    flow::request_sync(self, &id, false, false);
                }
            }
        }
    }

    /// Stop the running job of a drive.
    pub(crate) fn stop(&mut self, id: &DriveId) {
        self.worker.stop(&id.0);
    }

    /// The sync line of the tray tooltip.
    pub(crate) fn tooltip_part(&self) -> Option<String> {
        flow::tooltip(self)
    }

    /// Vault locks the guard thread already did, to clear the GUI's memory.
    pub(crate) fn take_vault_events(&mut self) -> Vec<VaultSignal> {
        std::mem::take(&mut self.signals)
    }

    /// Disks may subscribe to refresh on arrival and removal. The stub's channel never delivers.
    pub(crate) fn subscribe(
        &mut self,
    ) -> crossbeam_channel::Receiver<sweeploom_devices::DeviceEvent> {
        crossbeam_channel::unbounded().1
    }

    /// The hub's view of each drive: presence, letter, armed. Package B2 calls this.
    pub(crate) fn apply_hub_rows(&mut self, rows: Vec<DriveRow>) {
        self.hub = rows;
    }

    /// Windows is locked: auto runs wait for sign-in. Package B2 calls this.
    pub(crate) fn set_windows_locked(&mut self, locked: bool) {
        self.windows_locked = locked;
    }

    /// Queue a signal for the vault. Package B2 calls this.
    pub(crate) fn push_vault_signal(&mut self, signal: VaultSignal) {
        self.signals.push(signal);
    }

    /// Remember a drive's GUID path on this PC (`drive-sync.local.json`). Package B2 calls this.
    pub(crate) fn set_guid(&mut self, id: &DriveId, guid: &str) {
        if self.guids.get(&id.0).map(String::as_str) != Some(guid) {
            self.guids.insert(id.0.clone(), guid.to_owned());
            flow::persist_guids(self);
        }
    }

    /// Replace the rows with fake ones.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self, rows: Vec<FakeDrive>) {
        let rows: Vec<DriveRow> = rows.into_iter().map(|fake| fake.row).collect();
        self.ui.selected = rows.first().map(|row| row.id.clone());
        self.fake = Some(rows);
    }

    /// The drive is set to lock this PC when it is removed.
    fn is_armed(&self, id: &DriveId) -> bool {
        let fake = self
            .fake
            .as_ref()
            .is_some_and(|rows| rows.iter().any(|r| &r.id == id && r.armed));
        fake || self.drive(&id.0).is_some_and(|drive| drive.lock_on_removal)
    }

    fn drive(&self, id: &str) -> Option<&DriveConfig> {
        self.cfg.drives.iter().find(|drive| drive.id == id)
    }

    fn has_vault_job(drive: &DriveConfig) -> bool {
        drive.jobs.iter().any(|job| job.source == Source::Vault)
    }
}

/// Vault › Drive Sync.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui_tab::ui(app, ui);
}

/// Settings › Drive Sync.
pub(crate) fn settings(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    settings::ui(app, ui, tier);
}

/// True while a Drive Sync dialog (job editor, preview, report, confirm) is open.
pub(crate) fn dialog_open(app: &SweepLoomApp) -> bool {
    app.drives.ui.dialog.is_some()
}
