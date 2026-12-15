//! The rows of the page: the hub's facts with this worker's run state laid over them, the toast,
//! the tooltip line, the vault check hook and saving.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sweeploom_drivesync::{DriveConfig, VaultCheck};

use super::config_io;
use super::config_rules;
use super::worker::VaultHook;
use super::{DriveId, DriveRow, Drives, Note, RowState};
use crate::theme::Tone;

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_secs(6);

/// A message over the Drive Sync tab.
#[derive(Clone, Debug)]
pub(super) struct Toast {
    /// The sentence.
    pub text: String,
    /// Its tone.
    pub tone: Tone,
    /// When it appeared.
    pub at: Instant,
}

impl Toast {
    /// Still showing at `now`.
    pub(super) fn alive(&self, now: Instant) -> bool {
        now.duration_since(self.at) < TOAST_FOR
    }
}

/// Show a toast.
pub(super) fn toast(drives: &mut Drives, text: impl Into<String>, tone: Tone) {
    drives.ui.toast = Some(Toast {
        text: text.into(),
        tone,
        at: Instant::now(),
    });
}

/// The vault check a vault job uses: open the file when the vault is unlocked, else only check its
/// structure (B.4.9). `unverified` is set when the vault was locked.
pub(super) fn vault_hook(unverified: Arc<AtomicBool>) -> VaultHook {
    Arc::new(move |bytes: &[u8]| {
        let session = sweeploom_vault::Layout::current()
            .load_session()
            .ok()
            .flatten();
        let check = match session {
            Some((_, dek)) => {
                sweeploom_vault::verify_opens_bytes(bytes, &dek).map(|()| VaultCheck::Verified)
            }
            None => sweeploom_vault::check_structure(bytes).map(|()| VaultCheck::StructureOnly),
        };
        let check = check.map_err(|error| error.to_string())?;
        unverified.store(check == VaultCheck::StructureOnly, Ordering::SeqCst);
        Ok(check)
    })
}

fn newest(drives: &Drives, id: &str) -> Option<SystemTime> {
    let ms = drives
        .ui
        .last
        .get(id)?
        .iter()
        .map(|run| run.finished_ms)
        .max()?;
    Some(UNIX_EPOCH + Duration::from_millis(ms))
}

/// The row of a configured drive: the hub's facts with this worker's state laid over them.
pub(super) fn row_of(drives: &Drives, drive: &DriveConfig) -> DriveRow {
    let id = DriveId(drive.id.clone());
    let mut row = drives
        .hub
        .iter()
        .find(|row| row.id == id)
        .cloned()
        .unwrap_or_else(|| DriveRow {
            id: id.clone(),
            name: drive.name.clone(),
            letter: None,
            present: false,
            sure: false,
            state: RowState::Absent,
            armed: false,
            attention: false,
            ask: None,
        });
    row.name.clone_from(&drive.name);
    let note = drives.notes.get(&drive.id);
    if row.present {
        let running = drives
            .worker
            .running
            .as_ref()
            .filter(|run| run.drive == drive.id);
        if let Some(run) = running {
            row.state = RowState::Running { pct: run.pct() };
        } else if drives.worker.busy_drive() == Some(drive.id.as_str()) {
            row.state = RowState::Running { pct: 0 };
        } else if matches!(row.state, RowState::Idle { .. }) {
            row.state = idle_state(drives, drive, note);
        }
    }
    let flagged = note.is_some_and(|n| n.review.is_some() || n.failed.is_some() || n.unverified);
    row.attention |= flagged || config_rules::problem(drive).is_some();
    row
}

fn idle_state(drives: &Drives, drive: &DriveConfig, note: Option<&Note>) -> RowState {
    if drives.worker.queued(&drive.id) {
        RowState::Queued
    } else if note.is_some_and(|n| n.review.is_some()) {
        RowState::NeedsReview
    } else if note.is_some_and(|n| n.failed.is_some()) {
        RowState::Failed
    } else {
        RowState::Idle {
            last: newest(drives, &drive.id),
        }
    }
}

/// "Syncing Backup-64 42%" or "Backup-64 needs review" for the tray tooltip.
pub(super) fn tooltip(drives: &Drives) -> Option<String> {
    let rows = drives.rows();
    if let Some((row, pct)) = rows.iter().find_map(|row| match row.state {
        RowState::Running { pct } => Some((row, pct)),
        _ => None,
    }) {
        return Some(format!("Syncing {} {pct}%", row.name));
    }
    let named = |state: RowState, what: &str| {
        let row = rows.iter().find(|row| row.state == state)?;
        Some(format!("{} {what}", row.name))
    };
    named(RowState::NeedsReview, "needs review").or_else(|| named(RowState::Failed, "sync failed"))
}

/// Write `drive-sync.json` (not in fake or inert mode); a failure shows a toast.
pub(super) fn persist(drives: &mut Drives) {
    if drives.inert || drives.fake.is_some() {
        return;
    }
    let result = drives
        .paths
        .as_ref()
        .map(|paths| config_io::save(&paths.config, &drives.cfg));
    if let Some(Err(error)) = result {
        toast(
            drives,
            format!("Could not save the Drive Sync settings: {error}"),
            Tone::Warn,
        );
    }
}

/// A person said "use it" to a copy of a drive: keep its serial number as the drive's own.
pub(super) fn adopt_serial(drives: &mut Drives, id: &DriveId, serial: u32) {
    let Some(drive) = drives.cfg.drives.iter_mut().find(|d| d.id == id.0) else {
        return;
    };
    drive.key.adopt_serial(serial);
    let line = format!("drive {} accepted a new serial number", drive.name);
    drives.log.line(&line);
    persist(drives);
}

/// Write the per-PC GUID cache.
pub(super) fn persist_guids(drives: &mut Drives) {
    if drives.inert || drives.fake.is_some() {
        return;
    }
    if let Some(paths) = &drives.paths {
        let _ = config_io::save_guids(&paths.local, &drives.guids);
    }
}
