//! Older vault copies on a drive lose their Windows Hello slots once, on arrival, and the app is told.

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
        unchanged: 0,
        failed: failed
            .iter()
            .map(|name| ((*name).to_owned(), "denied".to_owned()))
            .collect(),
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
    let first = strip_copies(&target).unwrap();
    assert_eq!(
        (first.rewritten, first.unchanged, first.failed.len()),
        (2, 1, 0)
    );
    let dir = root.join("drive").join(".sweeploom-sync").join("vault");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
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
    let second = strip_copies(&target).unwrap();
    assert_eq!(
        (second.rewritten, second.unchanged),
        (0, 3),
        "once per drive"
    );
    assert!(prepare_vault(b"not a vault").is_err());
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
    assert_eq!(strip_copies(&target).unwrap(), StripReport::default());
}
