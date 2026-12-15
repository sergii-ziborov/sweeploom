//! What the guard thread knows about each configured drive, and how a volume matches a drive
//! (B.2). No egui types: the GUI only mirrors the `DriveRow`s built here.

use std::time::{Instant, SystemTime};

use sweeploom_devices::Ident;
use sweeploom_drivesync::DriveConfig;

use super::lock_rule::ArmSignal;
use super::{Ask, DriveId, DriveRow, RowState};
use crate::prefs::Prefs;

/// What the guard needs to know about one configured drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyDrive {
    pub id: DriveId,
    pub name: String,
    pub serial: u32,
    /// Serial numbers the person already said yes to for this drive (newest first).
    pub serial_history: Vec<u32>,
    /// The marker id as the hyphenated text of the uuid.
    pub marker: String,
    pub fs: String,
    pub size: u64,
    /// Matched by serial, size and file system only (no marker could be written).
    pub serial_only: bool,
    pub auto_start: bool,
    pub lock_on_removal: bool,
    pub lock_vault: bool,
    /// At least one enabled job.
    pub has_jobs: bool,
}

impl KeyDrive {
    pub(crate) fn from_config(config: &DriveConfig) -> Self {
        Self {
            id: DriveId(config.id.clone()),
            name: config.name.clone(),
            serial: config.key.serial,
            serial_history: config.key.serial_history.clone(),
            marker: config.key.marker.to_string(),
            fs: config.key.fs.clone(),
            size: config.key.size,
            serial_only: config.key.serial_only,
            auto_start: config.auto_start,
            lock_on_removal: config.lock_on_removal,
            lock_vault: config.lock_vault_on_removal,
            has_jobs: config.jobs.iter().any(|job| job.enabled),
        }
    }

    /// "Use it" was answered for a copy with this serial number.
    pub(crate) fn adopt_serial(&mut self, new: u32) {
        sweeploom_drivesync::adopt_serial(&mut self.serial, &mut self.serial_history, new);
    }
}

/// The preferences the guard thread reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    /// "Allow key drives to lock this PC".
    pub master: bool,
    /// Show a notice instead of locking.
    pub test_mode: bool,
    /// Do not lock after Safely Remove Hardware.
    pub skip_safe_remove: bool,
    /// `drives_auto`.
    pub auto_start: bool,
    /// Clear the vault session when Windows locks or sleeps.
    pub vault_on_os_lock: bool,
}

impl Settings {
    pub(crate) fn from_prefs(prefs: &Prefs) -> Self {
        let p = &prefs.vault;
        Self {
            master: p.lock_master,
            test_mode: p.lock_test_mode,
            skip_safe_remove: p.lock_skip_safe_remove,
            auto_start: p.drives_auto,
            vault_on_os_lock: p.vault_lock_on_os_lock,
        }
    }
}

/// How a present volume relates to a configured drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    /// Serial and marker both match.
    Exact,
    /// Key-only drive: serial, size and file system match.
    SerialOnly,
    /// Maybe the drive, maybe a copy of it: no job runs and nothing is written until a person
    /// says yes (the marker is missing, or the marker matches but the serial is new).
    NeedsConfirm(Ask),
    /// Not this drive.
    NoMatch,
}

impl Identity {
    /// Sure enough to arm and to start jobs.
    pub(crate) fn is_sure(self) -> bool {
        matches!(self, Self::Exact | Self::SerialOnly)
    }

    /// The question a person must answer, if there is one.
    pub(crate) fn ask(self) -> Option<Ask> {
        match self {
            Self::NeedsConfirm(ask) => Some(ask),
            _ => None,
        }
    }
}

/// Match one identified volume (and its marker, if the drive has one) against a drive.
pub(crate) fn match_drive(key: &KeyDrive, ident: &Ident, marker: Option<&str>) -> Identity {
    let serial_eq = ident.serial == Some(key.serial);
    if key.serial_only {
        let same = serial_eq && ident.fs.eq_ignore_ascii_case(&key.fs) && ident.size == key.size;
        return if same {
            Identity::SerialOnly
        } else {
            Identity::NoMatch
        };
    }
    match marker {
        Some(found) if found.eq_ignore_ascii_case(&key.marker) => {
            // The marker is a plain file anyone can copy to another stick: a new serial is a
            // question, unless the person already said yes to that serial.
            let known = serial_eq
                || ident
                    .serial
                    .is_some_and(|s| key.serial_history.contains(&s));
            if known {
                Identity::Exact
            } else {
                Identity::NeedsConfirm(Ask::SerialChanged)
            }
        }
        None if serial_eq => Identity::NeedsConfirm(Ask::MarkerMissing),
        _ => Identity::NoMatch,
    }
}

fn within_percent(a: u64, b: u64, percent: u64) -> bool {
    a.abs_diff(b).saturating_mul(100) <= a.max(b).saturating_mul(percent)
}

/// A BitLocker-locked volume cannot be read, so only its size can say which drive it might be.
pub(crate) fn locked_may_be(key: &KeyDrive, ident: &Ident) -> bool {
    ident.size > 0 && key.size > 0 && within_percent(ident.size, key.size, 1)
}

/// The size is off by more than 1 percent from what was recorded (a warning, not a mismatch).
pub(crate) fn size_changed(key: &KeyDrive, ident: &Ident) -> bool {
    key.size > 0 && ident.size > 0 && !within_percent(ident.size, key.size, 1)
}

/// Where a drive is in the arrival pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Absent,
    Settling,
    /// BitLocker-locked.
    Locked,
    Present,
}

/// What the run worker last said about this drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Idle,
    Queued,
    Running(u8),
    NeedsReview,
    Failed,
}

/// What the run worker (B3) reports to the guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunStatus {
    Running(u8),
    NeedsReview,
    Failed,
    /// The run ended; `done` is true only for `Outcome::Done`.
    Finished {
        done: bool,
    },
}

/// A run the guard hands to the worker. The worker builds its roots from `guid_path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RunRequest {
    pub drive: DriveId,
    pub guid_path: String,
    pub ident: Ident,
    /// Started by an arrival (not by Sync now).
    pub auto: bool,
}

pub(crate) struct DriveState {
    pub guid: Option<String>,
    pub phase: Phase,
    pub ident: Option<Ident>,
    pub identity: Option<Identity>,
    pub armed: bool,
    pub signal: ArmSignal,
    pub run: Run,
    pub last: Option<SystemTime>,
    pub last_done: bool,
    pub ran_this_arrival: bool,
    pub removed_at: Option<Instant>,
    pub not_before: Option<Instant>,
    pub note: Option<String>,
}

impl DriveState {
    pub(crate) fn new() -> Self {
        Self {
            guid: None,
            phase: Phase::Absent,
            ident: None,
            identity: None,
            armed: false,
            signal: ArmSignal::Interface,
            run: Run::Idle,
            last: None,
            last_done: false,
            ran_this_arrival: false,
            removed_at: None,
            not_before: None,
            note: None,
        }
    }

    /// The volume is gone: forget it, keep what must survive a re-insert.
    pub(crate) fn clear_volume(&mut self) {
        let (last, last_done) = (self.last, self.last_done);
        *self = Self::new();
        (self.last, self.last_done) = (last, last_done);
    }

    /// Present, and sure enough to act on.
    pub(crate) fn identified(&self) -> bool {
        self.phase == Phase::Present && self.identity.is_some_and(Identity::is_sure)
    }

    fn letter(&self) -> Option<char> {
        let mount = self
            .ident
            .as_ref()?
            .mounts
            .first()?
            .to_string_lossy()
            .into_owned();
        let mut chars = mount.chars();
        let (letter, colon) = (chars.next()?, chars.next()?);
        (colon == ':' && letter.is_ascii_alphabetic()).then(|| letter.to_ascii_uppercase())
    }

    /// The row the GUI shows.
    pub(crate) fn row(&self, key: &KeyDrive) -> DriveRow {
        let ask = self
            .identity
            .and_then(Identity::ask)
            .filter(|_| self.phase == Phase::Present);
        let state = match (self.phase, self.run) {
            (Phase::Absent, _) => RowState::Absent,
            (Phase::Settling, _) => RowState::Settling,
            (Phase::Locked, _) => RowState::Locked,
            (Phase::Present, Run::Idle) => RowState::Idle { last: self.last },
            (Phase::Present, Run::Queued) => RowState::Queued,
            (Phase::Present, Run::Running(pct)) => RowState::Running { pct },
            (Phase::Present, Run::NeedsReview) => RowState::NeedsReview,
            (Phase::Present, Run::Failed) => RowState::Failed,
        };
        DriveRow {
            id: key.id.clone(),
            name: key.name.clone(),
            letter: self.letter(),
            present: self.phase != Phase::Absent,
            sure: self.identified(),
            state,
            armed: self.armed,
            attention: ask.is_some() || matches!(self.run, Run::NeedsReview | Run::Failed),
            ask,
        }
    }
}

/// The sync line of the tray tooltip.
pub(crate) fn tooltip(rows: &[DriveRow]) -> Option<String> {
    rows.iter().find_map(|row| match row.state {
        RowState::Running { pct } => Some(format!("Syncing {} {pct}%", row.name)),
        RowState::NeedsReview => Some(format!("{} needs review", row.name)),
        RowState::Failed => Some(format!("{} sync failed", row.name)),
        _ => None,
    })
}
