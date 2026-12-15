//! Tests of the rows, the tooltip and the status slot of a drive (no egui drawing).
//! Everything runs in temp folders; no device, no volume and no real vault is touched.

use std::path::PathBuf;

use sweeploom_drivesync::{Progress, ReviewReason};

use super::fake::{self, Scene};
use super::ui_drive::slot;
use super::ui_slot::{Slot, SlotAct};
use super::ui_tab::view;
use super::worker::Running;
use super::{DriveId, DriveRow, Drives, RowState};
use crate::prefs::Prefs;
use crate::theme::Tone;

pub(super) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sl-b3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn fake_drives(scene: Scene) -> Drives {
    let mut drives = Drives::inert();
    drives.inject_shot_fake(scene);
    drives
}

pub(super) fn hub_row(state: RowState) -> DriveRow {
    DriveRow {
        id: DriveId("d-backup".to_owned()),
        name: "old".into(),
        letter: Some('E'),
        present: true,
        sure: true,
        state,
        armed: false,
        attention: false,
        ask: None,
    }
}

#[test]
fn rows_show_the_run_state_over_the_hub_and_the_notes() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    let first = |drives: &Drives| drives.rows().remove(0);
    assert_eq!(
        first(&drives).state,
        RowState::Absent,
        "no hub row means not connected"
    );
    drives.apply_hub_rows(vec![hub_row(RowState::Idle { last: None })]);
    assert_eq!(first(&drives).name, "Backup-64", "the settings name wins");
    assert!(matches!(first(&drives).state, RowState::Idle { .. }));
    drives.notes.entry("d-backup".into()).or_default().review = Some(ReviewReason::EmptySource);
    assert_eq!(first(&drives).state, RowState::NeedsReview);
    assert!(first(&drives).attention);
    drives.notes.get_mut("d-backup").unwrap().review = None;
    drives.notes.get_mut("d-backup").unwrap().failed = Some("x".into());
    assert_eq!(first(&drives).state, RowState::Failed);
    drives.worker.running = Some(Running {
        drive: "d-backup".into(),
        job: "j-work".into(),
        progress: Progress {
            files_done: 0,
            files_total: 0,
            bytes_done: 50,
            bytes_total: 100,
            current: None,
        },
    });
    assert_eq!(first(&drives).state, RowState::Running { pct: 50 });
    assert_eq!(
        drives.tooltip_part().as_deref(),
        Some("Syncing Backup-64 50%")
    );
}

#[test]
fn the_tooltip_names_a_review_or_a_failure() {
    let drives = fake_drives(Scene::Review);
    assert_eq!(
        drives.tooltip_part().as_deref(),
        Some("Backup-64 needs review")
    );
    let drives = fake_drives(Scene::Running);
    assert_eq!(
        drives.tooltip_part().as_deref(),
        Some("Syncing Backup-64 42%")
    );
    assert_eq!(Drives::inert().tooltip_part(), None);
}

fn slot_text(drives: &Drives, state: RowState) -> Option<Slot> {
    let mut view = view(drives, &Prefs::default());
    view.rows[0].state = state;
    let row = view.rows[0].clone();
    slot(&view, &row)
}

#[test]
fn the_status_slot_follows_the_priority_order() {
    let mut drives = fake_drives(Scene::Running);
    drives.cfg.drives[0].auto_start = true;
    drives.autostart = Some(true);
    let idle = RowState::Idle { last: None };
    let text = |drives: &Drives| {
        slot_text(drives, idle.clone())
            .map(|s| s.text)
            .unwrap_or_default()
    };
    assert!(text(&drives).starts_with("SweepLoom starts with Windows off"));
    drives
        .notes
        .entry("d-backup".into())
        .or_default()
        .unverified = true;
    assert!(text(&drives).starts_with("Vault backed up, not verified"));
    drives.cfg.drives[0].root_dir = "..".to_owned();
    assert_eq!(text(&drives), "Fix the settings of this drive.");
    let many = ReviewReason::ManyDeletes {
        files: 412,
        pct: 38,
    };
    drives.notes.get_mut("d-backup").unwrap().review = Some(many);
    assert_eq!(
        text(&drives),
        "Review needed: 412 files would be deleted (38%)."
    );
    drives.notes.get_mut("d-backup").unwrap().failed = Some("The drive could not be read.".into());
    assert_eq!(
        text(&drives),
        "Last run failed: The drive could not be read."
    );
    let locked = slot_text(&drives, RowState::Locked).unwrap();
    assert!(locked.text.starts_with("Unlock the drive in "));
    assert_eq!(locked.tone, Tone::Caution);
    assert_eq!(locked.action.map(|(_, act)| act), Some(SlotAct::Explorer));
    assert!(slot_text(&drives, RowState::Settling).unwrap().spinner);
}

#[test]
fn queued_says_why_and_nothing_shows_for_a_quiet_drive() {
    let mut drives = fake_drives(Scene::Review);
    drives.notes.clear();
    let mut v = view(&drives, &Prefs::default());
    v.rows[0].state = RowState::Queued;
    let row = v.rows[0].clone();
    assert_eq!(
        slot(&v, &row).unwrap().text,
        "Waiting for you to sign in to Windows."
    );
    v.windows_locked = false;
    assert_eq!(
        slot(&v, &row).unwrap().text,
        "Waiting for another sync to finish."
    );
    v.rows[0].state = RowState::Idle { last: None };
    let row = v.rows[0].clone();
    assert_eq!(slot(&v, &row), None);
}

#[test]
fn the_hub_hands_over_signals_locks_and_guids() {
    let mut drives = Drives::inert();
    drives.push_vault_signal(super::VaultSignal::OsLocked);
    drives.push_vault_signal(super::VaultSignal::KeyRemoved);
    assert_eq!(drives.take_vault_events().len(), 2);
    assert!(drives.take_vault_events().is_empty());
    drives.set_guid(&DriveId("d-1".into()), "\\\\?\\Volume{a}\\");
    assert_eq!(
        drives.guids.get("d-1").map(String::as_str),
        Some("\\\\?\\Volume{a}\\")
    );
    drives.set_windows_locked(true);
    assert!(drives.windows_locked);
}
