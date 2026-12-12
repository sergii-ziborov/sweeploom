//! Drive Sync, key drives and lock on removal: the GUI side. Frozen signatures (Vault P0).
//!
//! **Stub.** Package B2 fills in the thread side (hub, guard, state, locker), B3 the worker and the
//! views. Until then nothing listens to devices, nothing syncs and nothing locks: every call is
//! inert and this module never calls `lock_workstation`.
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

use eframe::egui;
use sweeploom_platform::UserLocations;

use crate::app::SweepLoomApp;
use crate::prefs::Prefs;
use crate::widgets::fit::Tier;

/// A drive's id in `drive-sync.json`, such as `d-5f2c41d0`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DriveId(pub String);

/// What a drive shows in lists, the tray panel and the status slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DriveRow {
    /// Id.
    pub id: DriveId,
    /// Name.
    pub name: String,
    /// Drive letter, display only.
    pub letter: Option<char>,
    /// The drive is connected.
    pub present: bool,
    /// What it is doing.
    pub state: RowState,
    /// Armed to lock this PC when removed.
    pub armed: bool,
    /// Needs attention (review, failure).
    pub attention: bool,
}

/// What a drive is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowState {
    /// Not connected.
    Absent,
    /// Connected; waiting for Windows to settle.
    Settling,
    /// Locked (BitLocker, or the PC is locked).
    Locked,
    /// Connected and nothing running.
    Idle {
        /// Last finished run.
        last: Option<std::time::SystemTime>,
    },
    /// Queued behind another job or a locked screen.
    Queued,
    /// Running.
    Running {
        /// Percent done.
        pct: u8,
    },
    /// A plan waits for a person.
    NeedsReview,
    /// The last run failed.
    Failed,
}

/// Fake rows for shots and tests (debug builds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FakeDrive {
    /// The row to show.
    pub row: DriveRow,
}

/// Sent after the guard thread has already deleted the session files; the GUI only clears memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VaultSignal {
    /// Windows locked the session.
    OsLocked,
    /// The PC is going to sleep.
    Sleep,
    /// A volume arrived (its GUID path).
    VolumeArrived(String),
    /// A volume was removed (its GUID path).
    VolumeRemoved(String),
    /// An armed key drive was removed.
    KeyRemoved,
}

/// Device listening, jobs and the guard.
pub(crate) struct Drives {
    inert: bool,
}

impl Drives {
    /// The real hub. Nothing starts until a drive is configured.
    pub(crate) fn new(_locations: &UserLocations, _prefs: &Prefs, fake: bool) -> Self {
        Self { inert: fake }
    }

    /// No threads, no devices: tests and the Mac App Store edition.
    pub(crate) fn inert() -> Self {
        Self { inert: true }
    }

    /// Runs every frame, including while hidden in the tray.
    pub(crate) fn frame(&mut self, _ctx: &egui::Context, _prefs: &Prefs) {}

    /// Every configured drive.
    pub(crate) fn rows(&self) -> Vec<DriveRow> {
        Vec::new()
    }

    /// Sync one drive, or every connected drive when `id` is `None`.
    pub(crate) fn sync_now(&mut self, _id: Option<&DriveId>) {}

    /// Stop the running job of a drive.
    pub(crate) fn stop(&mut self, _id: &DriveId) {}

    /// The sync line of the tray tooltip.
    pub(crate) fn tooltip_part(&self) -> Option<String> {
        None
    }

    /// Vault locks the guard thread already did, to clear the GUI's memory.
    pub(crate) fn take_vault_events(&mut self) -> Vec<VaultSignal> {
        Vec::new()
    }

    /// Disks may subscribe to refresh on arrival and removal. The stub's channel never delivers.
    pub(crate) fn subscribe(
        &mut self,
    ) -> crossbeam_channel::Receiver<sweeploom_devices::DeviceEvent> {
        crossbeam_channel::unbounded().1
    }

    /// Replace the rows with fake ones.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self, _rows: Vec<FakeDrive>) {}
}

/// Vault › Drive Sync.
pub(crate) fn ui(_app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    crate::widgets::caption(
        ui,
        "Drive Sync copies folders onto a drive when you plug it in.",
    );
}

/// Settings › Drive Sync.
pub(crate) fn settings(_app: &mut SweepLoomApp, ui: &mut egui::Ui, _tier: Tier) {
    crate::widgets::caption(ui, "Drive Sync settings.");
}

/// True while a Drive Sync dialog (job editor, preview, report, confirm) is open.
pub(crate) fn dialog_open(_app: &SweepLoomApp) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_listens_to_nothing_and_has_no_rows() {
        let mut drives = Drives::inert();
        assert!(drives.rows().is_empty() && drives.tooltip_part().is_none());
        assert!(drives.take_vault_events().is_empty());
        assert!(drives.subscribe().try_recv().is_err());
        drives.sync_now(None);
        drives.stop(&DriveId("d-1".into()));
        assert!(drives.inert);
    }
}
