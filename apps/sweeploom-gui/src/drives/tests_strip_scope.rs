//! What the arrival strip reaches and what it leaves: the live vault folder stays as it is,
//! folders of deleted jobs are found, Stop stops it, and only Hello data counts for the app.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use sweeploom_drivesync::StripReport;

use super::fake;
use super::worker::{Msg, Target, strip_copies};
use super::{Drives, flow};

/// A raw vault header with one Hello slot, as an older folder job copied it.
fn raw() -> Vec<u8> {
    br#"{"version":2,"salt":"s","dek_nonce":"n","dek":"d","body_nonce":"b","body":"x","hello":[{"device":"pc"}]}"#
        .to_vec()
}

fn holds_hello(path: &PathBuf) -> bool {
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains("hello")
}

fn drive(name: &str) -> (PathBuf, Target) {
    let root = std::env::temp_dir().join(format!("sl-scope-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".sweeploom-sync")).unwrap();
    let target = Target {
        guid: root.to_string_lossy().into_owned(),
        root_dir: "SweepLoom Sync".into(),
        fs: "exFAT".into(),
        vault: None,
    };
    (root, target)
}

fn put(path: &PathBuf, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn the_live_vault_folder_on_the_drive_is_left_alone_and_old_job_folders_are_found() {
    let (root, mut target) = drive("live");
    let sync = root.join("SweepLoom Sync");
    let live = sync.join("Work").join("Vault").join("vault.slv.json");
    put(&live, &raw());
    let gone = sync.join("Deleted job").join("vault.slv.json");
    put(&gone, &raw());
    target.vault = Some(live.clone());
    let report = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert!(holds_hello(&live), "this PC's vault keeps its Hello slot");
    assert!(!holds_hello(&gone), "no job names this folder any more");
    assert_eq!((report.rewritten, report.skipped.len()), (1, 1));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_stopped_strip_writes_nothing_more_and_walks_again_next_time() {
    let (root, target) = drive("stop");
    let copy = root.join("SweepLoom Sync").join("A").join("vault.slv.json");
    put(&copy, &raw());
    let stopped = strip_copies(&target, &AtomicBool::new(true)).unwrap();
    assert!(stopped.stopped && holds_hello(&copy));
    let next = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert!(next.complete && !holds_hello(&copy));
    let after = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (after.known, after.rewritten),
        (1, 0),
        "a clean file is not read again"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stop_drops_a_queued_strip_of_the_drive() {
    let (root, target) = drive("queued");
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    drives.guids.insert("d-backup".into(), target.guid.clone());
    drives.vault_file = Box::new(|| None);
    super::strip_note::request_strip(&mut drives, "d-backup");
    drives.stop(&super::DriveId("d-backup".into()));
    drives.worker.pump(&egui::Context::default());
    assert!(!drives.worker.is_busy(), "nothing left to run");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn only_part_files_that_held_hello_data_count_for_the_rotation_offer() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    let report = StripReport {
        rewritten: 1,
        parts_removed: 3,
        parts_hello: 1,
        parts_restored: 1,
        ..StripReport::default()
    };
    let msg = Msg::Stripped {
        drive: "d-backup".into(),
        result: Ok(report),
    };
    flow::on_msg(&mut drives, &egui::Context::default(), msg);
    assert_eq!(drives.take_stripped(), 2, "one copy and one raw part file");
    let msg = Msg::Stripped {
        drive: "d-backup".into(),
        result: Ok(StripReport {
            parts_removed: 2,
            ..StripReport::default()
        }),
    };
    flow::on_msg(&mut drives, &egui::Context::default(), msg);
    assert_eq!(
        drives.take_stripped(),
        0,
        "part files of a rewrite held none"
    );
}
