//! Tests of a sync on the worker thread: refusals, failures and what the page keeps.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use sweeploom_drivesync::Source;

use super::config_io::Status;
use super::fake::{self, Scene};
use super::tests_state::{fake_drives, hub_row};
use super::ui_tab::view;
use super::{DriveId, Drives, RowState, flow};
use crate::prefs::Prefs;

pub(super) fn live_drives() -> Drives {
    let mut drives = Drives::blank(false);
    // Tests never read the saved vault folder pointer of the real user.
    drives.vault_file = Box::new(|| None);
    drives.cfg = fake::config();
    drives
        .guids
        .insert("d-backup".into(), "\\\\?\\Volume{backup}\\".into());
    drives.apply_hub_rows(vec![hub_row(RowState::Idle { last: None })]);
    drives
}

pub(super) fn settle(drives: &mut Drives) {
    let ctx = eframe::egui::Context::default();
    let prefs = Prefs::default();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        drives.frame(&ctx, &prefs);
        if !drives.worker.is_busy() && !drives.worker.queued("d-backup") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drives.frame(&ctx, &prefs);
}

#[test]
fn a_sync_runs_on_the_worker_and_a_missing_drive_or_folder_fails_in_words() {
    let mut drives = live_drives();
    drives.cfg.drives[0]
        .jobs
        .retain(|job| job.source != Source::Vault);
    drives.sync_now(Some(&DriveId("d-backup".into())));
    assert!(drives.worker.queued("d-backup"));
    settle(&mut drives);
    let note = drives.notes.get("d-backup").cloned().unwrap_or_default();
    // The real engine runs: the fake drive has no volume, so the sync fails in plain words.
    assert!(
        note.failed
            .as_deref()
            .is_some_and(|t| !t.is_empty() && !t.contains("not available")),
        "{note:?}"
    );
    assert_eq!(drives.rows()[0].state, RowState::Failed);
    let kept = drives.ui.last.get("d-backup").cloned().unwrap_or_default();
    assert!(!kept.is_empty() && kept.iter().all(|run| run.status == Status::Failed));
    assert!(
        drives
            .ui
            .toast
            .as_ref()
            .is_some_and(|t| t.text.starts_with("Sync failed"))
    );
    assert!(!drives.worker.is_busy() && drives.worker.running.is_none());
}

#[test]
fn a_sync_of_a_drive_that_is_not_there_is_refused_with_a_toast() {
    let mut drives = live_drives();
    drives.apply_hub_rows(Vec::new());
    drives.sync_now(Some(&DriveId("d-backup".into())));
    assert!(!drives.worker.queued("d-backup"));
    let toast = drives.ui.toast.as_ref().map(|t| t.text.as_str());
    assert_eq!(toast, Some("Connect Backup-64 first."));
    drives.sync_now(None);
    assert!(!drives.worker.is_busy());
}

#[test]
fn a_drive_without_a_known_volume_or_folders_is_refused() {
    let mut drives = live_drives();
    drives.guids.clear();
    flow::request_sync(&mut drives, "d-backup", true, false);
    assert!(
        drives
            .ui
            .toast
            .as_ref()
            .unwrap()
            .text
            .contains("not recognized")
    );
    drives.guids.insert("d-backup".into(), "g".into());
    drives.cfg.drives[0].jobs.clear();
    flow::request_sync(&mut drives, "d-backup", true, false);
    assert_eq!(
        drives.ui.toast.as_ref().unwrap().text,
        "Add a folder to sync first."
    );
    drives.cfg.drives[0].root_dir = "C:\\".into();
    flow::request_sync(&mut drives, "d-backup", true, false);
    assert!(
        drives
            .ui
            .toast
            .as_ref()
            .unwrap()
            .text
            .contains("Fix the settings")
    );
}

#[test]
fn stop_drops_a_queued_sync() {
    let mut drives = live_drives();
    flow::request_sync(&mut drives, "d-backup", false, false);
    assert!(drives.worker.queued("d-backup"));
    drives.stop(&DriveId("d-backup".into()));
    assert!(!drives.worker.queued("d-backup"));
    assert!(!drives.unverified.load(Ordering::SeqCst));
}

#[test]
fn fake_mode_writes_nothing_and_a_damaged_file_shows_on_the_toolbar() {
    let mut drives = fake_drives(Scene::Running);
    drives.damaged = true;
    flow::persist(&mut drives);
    flow::persist_guids(&mut drives);
    assert!(view(&drives, &Prefs::default()).damaged);
}

#[test]
fn a_vault_job_without_a_vault_folder_fails_before_anything_runs() {
    let mut drives = live_drives();
    drives.cfg.drives[0]
        .jobs
        .retain(|job| job.source == Source::Vault);
    drives.sync_now(Some(&DriveId("d-backup".into())));
    settle(&mut drives);
    let failed = drives.notes["d-backup"].failed.clone().unwrap_or_default();
    assert!(failed.contains("No vault folder is set"), "{failed}");
    assert!(!drives.worker.is_busy());
}
