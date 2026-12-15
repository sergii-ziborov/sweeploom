//! The arrival strip never touches a live vault and never loses a copy: leftovers of a cut
//! rewrite are settled, the whole sync folder and numbered archive names are found, the walk
//! stops when asked and is done once per drive. The strip is the stand-in of `tests_vault_strip`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::archive;
use crate::fs::StdFs;
use crate::names::{case_name, part_name};
use crate::tests_util::{Fx, fx};
use crate::tests_vault_strip::{PLANTED, leaks, strip, strip_on, with_hello};
use crate::types::{Mode, TargetFsKind};
use crate::vault_strip_lock::hold;
use crate::{StripScope, strip_vault_copies};

fn sync_dir(f: &Fx) -> PathBuf {
    f.vol.join("Sync")
}

fn put(dir: &PathBuf, name: &str, bytes: &[u8]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn holds_hello(path: &PathBuf) -> bool {
    String::from_utf8_lossy(&fs::read(path).unwrap()).contains(PLANTED)
}

#[test]
fn a_live_vault_on_the_drive_is_never_read_or_written() {
    let f = fx(TargetFsKind::ExFat);
    let sync = sync_dir(&f);
    // A vault folder on the drive that another process is writing right now: its lock is held.
    let locked = sync.join("Work").join("SweepLoom");
    let live = put(&locked, "vault.slv.json", &with_hello("live"));
    let held = hold(&put(&locked, "vault.slv.lock", b""));
    put(
        &locked.join("backups"),
        "vault.slv.v1-backup.json",
        &with_hello("b"),
    );
    // The configured vault folder, before its first write made the lock.
    let named = sync.join("Docs").join("Vault");
    let fresh = put(&named, "vault.slv.json", &with_hello("fresh"));
    let copy = put(&sync.join("Old"), "vault.slv.json", &with_hello("copy"));
    let cancel = AtomicBool::new(false);
    let scope = StripScope {
        folders: &[sync],
        live: std::slice::from_ref(&named),
        cancel: &cancel,
    };
    let r = strip_vault_copies(&f.roots.meta, &scope, &StdFs, &strip).unwrap();
    assert_eq!(r.rewritten, 1, "only the old copy");
    assert!(
        holds_hello(&live) && holds_hello(&fresh),
        "live vaults keep their slots"
    );
    assert!(!holds_hello(&copy));
    assert_eq!(r.skipped.len(), 2, "{:?}", r.skipped);
    assert!(r.failed.is_empty());
    // A vault in use is tried again on the next arrival: the walk is not complete.
    assert!(!r.complete && !f.roots.meta.join("vault-strip.json").exists());
    drop(held);
}

#[test]
fn a_leftover_that_is_the_only_clean_copy_is_renamed_into_place() {
    let f = fx(TargetFsKind::ExFat);
    let dir = sync_dir(&f).join("Work");
    let clean = strip(&with_hello("one")).unwrap();
    // The rewrite's rename was cut: only the stripped part file is left.
    let only = put(&dir, &part_name("vault.slv.json"), &clean);
    // A whole raw part file whose final file is gone: the only copy, with Hello data.
    let raw = put(
        &dir,
        &part_name("vault.slv.v1-backup.json"),
        &with_hello("raw"),
    );
    // A raw case-rename temporary cut short: never a whole file.
    let cut = with_hello("cut");
    let torn = put(&dir, &case_name("vault.slv.v2.json"), &cut[..cut.len() / 2]);
    // A clean part file next to its final file.
    put(&dir, "vault.slv.pre-rekey-1.json", &clean);
    let extra = put(&dir, &part_name("vault.slv.pre-rekey-1.json"), &clean);
    let r = strip_on(&f.roots.meta, &[sync_dir(&f)], &StdFs);
    assert_eq!(
        fs::read(dir.join("vault.slv.json")).unwrap(),
        clean,
        "not lost"
    );
    assert_eq!(
        fs::read(dir.join("vault.slv.v1-backup.json")).unwrap(),
        strip(&with_hello("raw")).unwrap(),
        "the only copy is kept, without its Hello data"
    );
    assert!(!only.exists() && !raw.exists() && !extra.exists() && !torn.exists());
    assert!(!dir.join("vault.slv.v2.json").exists());
    assert_eq!(
        (r.parts_restored, r.parts_removed, r.parts_hello),
        (2, 2, 1)
    );
    assert!(r.failed.is_empty() && r.complete);
    assert!(leaks(&f).is_empty());
}

#[test]
fn numbered_archive_names_case_temporaries_and_old_job_folders_are_found() {
    let f = fx(TargetFsKind::ExFat);
    let run = archive::root(&f.roots.meta)
        .join("2026-12-01_090000")
        .join("Work ~j-work");
    put(&run, "vault.slv.json", &with_hello("a"));
    let numbered = put(&run, "vault.slv.json (2)", &with_hello("b"));
    // The folder of a job that was deleted: no job names it any more.
    let gone = sync_dir(&f).join("Deleted job");
    put(&gone, "vault.slv.json", &with_hello("c"));
    let tmp = put(&gone, &case_name("vault.slv.json"), &with_hello("d"));
    assert_eq!(leaks(&f).len(), 4);
    let r = strip_on(&f.roots.meta, &[sync_dir(&f)], &StdFs);
    assert!(leaks(&f).is_empty(), "{:?}", leaks(&f));
    assert!(numbered.exists() && !tmp.exists());
    assert_eq!((r.rewritten, r.parts_removed, r.parts_hello), (3, 1, 1));
}

#[test]
fn a_stopped_walk_is_not_marked_done_and_a_new_folder_is_walked() {
    let f = fx(TargetFsKind::ExFat);
    let copy = put(&sync_dir(&f).join("A"), "vault.slv.json", &with_hello("a"));
    let stop = AtomicBool::new(true);
    let folders = [sync_dir(&f)];
    let scope = StripScope {
        folders: &folders,
        live: &[],
        cancel: &stop,
    };
    let r = strip_vault_copies(&f.roots.meta, &scope, &StdFs, &strip).unwrap();
    assert!(r.stopped && !r.complete && holds_hello(&copy));
    let r = strip_on(&f.roots.meta, &folders, &StdFs);
    assert!(!r.stopped && r.complete && !holds_hello(&copy));
    let again = strip_on(&f.roots.meta, &folders, &StdFs);
    assert_eq!(
        (again.known, again.unchanged, again.rewritten),
        (1, 0, 0),
        "a clean file is not read again"
    );
    let other = f.vol.join("Other");
    let late = put(&other, "vault.slv.json", &with_hello("late"));
    assert_eq!(strip_on(&f.roots.meta, &[other], &StdFs).rewritten, 1);
    assert!(!holds_hello(&late));
}

#[test]
fn plan_recovery_keeps_the_only_clean_copy_and_a_newer_hidden_vault_file() {
    let f = fx(TargetFsKind::ExFat);
    f.put("a.txt", b"a", 10);
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    let dir = f.roots.target.clone();
    let clean = strip(&with_hello("one")).unwrap();
    let part = put(&dir, &part_name("vault.slv.json"), &clean);
    // A raw case-rename temporary next to a newer vault file the target listing hides.
    let newer = strip(&with_hello("newer")).unwrap();
    put(&dir, "vault.slv.v2.json", &newer);
    let tmp = put(&dir, &case_name("vault.slv.v2.json"), &with_hello("old"));
    // A clean temporary whose final name is free goes back.
    let back = put(&dir, &case_name("vault.slv.v3.json"), &clean);
    f.plan(&job, &StdFs).unwrap();
    assert!(!part.exists() && !tmp.exists() && !back.exists());
    assert_eq!(f.target("vault.slv.json"), Some(clean.clone()));
    assert_eq!(f.target("vault.slv.v2.json"), Some(newer));
    assert_eq!(f.target("vault.slv.v3.json"), Some(clean));
    assert!(leaks(&f).is_empty());
}
