//! Older vault files on a drive lose their Windows Hello slots once, on arrival, and the app is told.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_drivesync::StripReport;
use sweeploom_vault::{KdfParams, bind_hello, create_with, drive_copy, has_hello, unlock};

use super::fake;
use super::tests_flow::toast;
use super::worker::{Msg, Target, prepare_vault, strip_copies};
use super::{Drives, flow};

const PASS: &str = "test-pass-ok";

fn report(rewritten: usize, failed: &[&str]) -> StripReport {
    StripReport {
        rewritten,
        failed: failed
            .iter()
            .map(|name| ((*name).to_owned(), "denied".to_owned()))
            .collect(),
        ..StripReport::default()
    }
}

fn stripped(drives: &mut Drives, result: Result<StripReport, String>) {
    let msg = Msg::Stripped {
        drive: "d-backup".into(),
        result,
    };
    flow::on_msg(drives, &egui::Context::default(), msg);
}

#[test]
fn rewritten_copies_are_counted_for_the_app_once() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    stripped(&mut drives, Ok(report(2, &[])));
    stripped(&mut drives, Ok(report(1, &[])));
    assert_eq!(drives.take_stripped(), 3);
    assert_eq!(drives.take_stripped(), 0, "the count is taken, not kept");
    stripped(&mut drives, Err("denied".into()));
    assert_eq!(
        drives.take_stripped(),
        0,
        "a folder that cannot be read counts nothing"
    );
    assert!(toast(&drives).is_empty());
}

#[test]
fn a_copy_that_could_not_be_rewritten_is_a_warning_not_a_stop() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    stripped(
        &mut drives,
        Ok(report(1, &["vault.slv.20261210-090000.damaged.json"])),
    );
    assert!(toast(&drives).is_empty(), "a damaged copy is only logged");
    stripped(
        &mut drives,
        Ok(report(1, &["vault.slv.20261210-090000.json"])),
    );
    assert!(toast(&drives).contains("could not be rewritten"));
    assert_eq!(
        drives.take_stripped(),
        2,
        "the copies that did go still count"
    );
}

/// A drive folder with a vault that has a Hello slot, and its file bytes.
fn drive_with_old_copies(name: &str) -> (std::path::PathBuf, Target, Vec<u8>) {
    let root = std::env::temp_dir().join(format!("sl-strip-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("vault");
    create_with(&folder, PASS, KdfParams::FAST).unwrap();
    let dek = unlock(&folder, PASS).unwrap();
    bind_hello(
        &folder,
        &dek,
        "pcone",
        "SweepLoom Vault key",
        &[5; 32],
        &[9; 256],
    )
    .unwrap();
    let bytes = std::fs::read(sweeploom_vault::vault_file(&folder)).unwrap();
    let meta = root.join("drive").join(".sweeploom-sync").join("vault");
    std::fs::create_dir_all(&meta).unwrap();
    std::fs::write(meta.join("vault.slv.20261208-090000.json"), &bytes).unwrap();
    std::fs::write(
        meta.join("vault.slv.20261209-090000.unverified.json"),
        &bytes,
    )
    .unwrap();
    let clean = drive_copy(&bytes).unwrap();
    std::fs::write(meta.join("vault.slv.20261210-090000.json"), &clean).unwrap();
    let target = Target {
        guid: root.join("drive").to_string_lossy().into_owned(),
        root_dir: "Sync".into(),
        fs: "exFAT".into(),
        vault: None,
    };
    (root, target, bytes)
}

#[test]
fn the_worker_rewrites_old_copies_once_and_they_still_open() {
    let (root, target, original) = drive_with_old_copies("once");
    assert!(has_hello(&original));
    let first = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (first.rewritten, first.unchanged, first.failed.len()),
        (2, 1, 0)
    );
    let dir = root.join("drive").join(".sweeploom-sync").join("vault");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "lock")
        {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(!has_hello(&bytes), "{path:?}");
        // Same vault, same body: the passphrase still opens a restored copy.
        let restore = root.join("restore");
        let _ = std::fs::remove_dir_all(&restore);
        std::fs::create_dir_all(&restore).unwrap();
        std::fs::write(sweeploom_vault::vault_file(&restore), &bytes).unwrap();
        unlock(&restore, PASS).unwrap();
        names.push(path.file_name().unwrap().to_string_lossy().into_owned());
    }
    names.sort();
    assert_eq!(
        names,
        [
            "vault.slv.20261208-090000.json",
            "vault.slv.20261209-090000.unverified.json",
            "vault.slv.20261210-090000.json",
        ],
        "names stay, nothing is left over"
    );
    let second = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (second.rewritten, second.unchanged),
        (0, 3),
        "once per drive"
    );
    assert!(prepare_vault(b"not a vault").is_err());
    let _ = std::fs::remove_dir_all(root);
}

/// Run the worker until it is idle and hand every answer to the page. True when a strip report
/// came back.
fn drain_worker(drives: &mut Drives, ctx: &egui::Context) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    let mut stripped = false;
    loop {
        drives.worker.pump(ctx);
        for msg in drives.worker.poll() {
            stripped |= matches!(msg, Msg::Stripped { .. });
            flow::on_msg(drives, ctx, msg);
        }
        if !drives.worker.is_busy() {
            return stripped;
        }
        assert!(Instant::now() < end, "the worker did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_arrival_strips_vault_copies_job_folders_and_part_files_through_the_worker() {
    let (root, target, original) = drive_with_old_copies("arrival");
    let drive = root.join("drive");
    let sync = drive.join("SweepLoom Sync");
    let work = sync.join("Work").join("AppData");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("vault.slv.json"), &original).unwrap();
    let pictures = sync.join("Pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    let part = pictures.join(".vault.slv.json.sweeploom-part");
    std::fs::write(&part, &original).unwrap();
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    drives.guids.insert("d-backup".into(), target.guid.clone());
    let ctx = egui::Context::default();
    super::strip_note::request_strip(&mut drives, "d-backup");
    drives.worker.pump(&ctx);
    assert_eq!(
        drives.worker.busy_drive(),
        Some("d-backup"),
        "busy and stoppable"
    );
    assert!(
        !drives.worker.holds("d-backup"),
        "a run of the drive may queue behind the strip"
    );
    assert!(drain_worker(&mut drives, &ctx));
    assert!(!has_hello(
        &std::fs::read(work.join("vault.slv.json")).unwrap()
    ));
    assert!(!part.exists(), "the part file of a vault file is gone");
    let vault = drive.join(".sweeploom-sync").join("vault");
    for entry in std::fs::read_dir(vault).unwrap() {
        assert!(!has_hello(&std::fs::read(entry.unwrap().path()).unwrap()));
    }
    assert_eq!(
        drives.take_stripped(),
        4,
        "two copies, one job file, one part"
    );
    // The next arrival finds nothing: no report, no count.
    super::strip_note::request_strip(&mut drives, "d-backup");
    drain_worker(&mut drives, &ctx);
    assert_eq!(drives.take_stripped(), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_drive_that_never_got_a_vault_copy_has_nothing_to_do() {
    let target = Target {
        guid: std::env::temp_dir()
            .join(format!("sl-strip-none-{}", std::process::id()))
            .to_string_lossy()
            .into_owned(),
        root_dir: "Sync".into(),
        fs: "exFAT".into(),
        vault: None,
    };
    let report = strip_copies(&target, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (report.rewritten, report.parts_removed, report.failed.len()),
        (0, 0, 0)
    );
}
