//! The arrival strip works on a folder only while it holds that folder's vault lock: a vault
//! process cannot commit between the strip's read and its rename. A lock held elsewhere skips the
//! folder and keeps the marker away; a lock file the strip made is removed on Windows (elsewhere
//! it is left), one that was there stays. A folder whose vault files are all recorded clean takes
//! no lock at all.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::archive;
use crate::fs::{Entry, Meta, StdFs, TargetFs, WriteSync};
use crate::names::{VAULT_LOCK, part_name};
use crate::tests_util::fx;
use crate::tests_vault_strip::{PLANTED, strip, strip_on, with_hello};
use crate::types::TargetFsKind;
use crate::vault_strip_lock::{hold, lock_held};

fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn holds_hello(path: &Path) -> bool {
    String::from_utf8_lossy(&fs::read(path).unwrap()).contains(PLANTED)
}

/// `StdFs` that records, for every read, part file and rename in a folder, whether that folder's
/// vault lock was held at that moment.
#[derive(Default)]
struct Watch(Mutex<Vec<(String, PathBuf, bool)>>);

impl Watch {
    fn note(&self, what: &str, path: &Path) {
        let dir = path.parent().unwrap();
        let held = lock_held(dir);
        self.0
            .lock()
            .unwrap()
            .push((what.into(), path.into(), held));
    }
}

impl TargetFs for Watch {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        self.note("part", path);
        StdFs.create_part(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.note("rename", to);
        StdFs.rename(from, to)
    }
    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
        StdFs.replace_with_backup(final_, part, backup)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        StdFs.remove_file(path)
    }
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        StdFs.create_dir_all(path)
    }
    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        StdFs.metadata(path)
    }
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        StdFs.read_dir(path)
    }
    fn free_space(&self, path: &Path) -> io::Result<u64> {
        StdFs.free_space(path)
    }
    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()> {
        StdFs.set_mtime(path, mtime)
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.note("read", path);
        StdFs.read(path)
    }
}

#[test]
fn every_read_and_rename_of_a_vault_file_happens_under_its_folders_lock() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let copied = put(&sync.join("Old"), "vault.slv.json", &with_hello("old"));
    // The only copy left as a part file by a yank: renamed into place, then rewritten.
    let only = sync.join("Cut");
    put(&only, &part_name("vault.slv.json"), &with_hello("cut"));
    let archived = put(
        &archive::root(&f.roots.meta).join("Job"),
        "vault.slv.json",
        &with_hello("archived"),
    );
    let watch = Watch::default();
    let r = strip_on(&f.roots.meta, &[sync], &watch);
    assert!(r.complete, "{r:?}");
    assert_eq!((r.rewritten, r.parts_restored), (2, 1), "{r:?}");
    assert!(!holds_hello(&copied) && !holds_hello(&archived));
    assert!(!holds_hello(&only.join("vault.slv.json")));
    let seen = watch.0.into_inner().unwrap();
    let vault_ops: Vec<_> = seen
        .iter()
        .filter(|(_, path, _)| path.to_string_lossy().contains("vault.slv"))
        .collect();
    assert!(vault_ops.iter().any(|(what, ..)| what == "rename"));
    assert!(vault_ops.iter().any(|(what, ..)| what == "read"));
    for (what, path, held) in &vault_ops {
        assert!(held, "{what} {path:?} without the lock");
    }
    for dir in [copied.parent().unwrap(), &only, archived.parent().unwrap()] {
        // Removed after the handle closes on Windows; elsewhere left, as the vault leaves it.
        assert_eq!(dir.join(VAULT_LOCK).exists(), cfg!(not(windows)), "{dir:?}");
    }
}

/// `StdFs` that refuses every write, as a write-protected drive does, and counts reads.
#[derive(Default)]
struct ReadOnly(Mutex<usize>);

fn denied<T>() -> io::Result<T> {
    Err(io::Error::from(io::ErrorKind::PermissionDenied))
}

impl TargetFs for ReadOnly {
    fn create_part(&self, _: &Path) -> io::Result<Box<dyn WriteSync>> {
        denied()
    }
    fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
        denied()
    }
    fn replace_with_backup(&self, _: &Path, _: &Path, _: &Path) -> io::Result<()> {
        denied()
    }
    fn remove_file(&self, _: &Path) -> io::Result<()> {
        denied()
    }
    fn create_dir_all(&self, _: &Path) -> io::Result<()> {
        denied()
    }
    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        StdFs.metadata(path)
    }
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        StdFs.read_dir(path)
    }
    fn free_space(&self, path: &Path) -> io::Result<u64> {
        StdFs.free_space(path)
    }
    fn set_mtime(&self, _: &Path, _: SystemTime) -> io::Result<()> {
        denied()
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        *self.0.lock().unwrap() += 1;
        StdFs.read(path)
    }
}

#[test]
fn a_folder_of_known_clean_files_takes_no_lock_and_makes_no_file() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let dir = sync.join("Clean");
    let clean = put(
        &dir,
        "vault.slv.json",
        &strip(&with_hello("clean")).unwrap(),
    );
    let first = strip_on(&f.roots.meta, std::slice::from_ref(&sync), &StdFs);
    assert!(first.complete && first.unchanged == 1, "{first:?}");
    let names = |dir: &Path| {
        let mut all: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        all.sort();
        all
    };
    // Someone holds the folder's lock: taking it would skip the folder and leave the walk
    // incomplete, so a complete walk shows the strip never asked for it.
    let held = hold(&dir.join(VAULT_LOCK));
    let before_held = names(&dir);
    let watch = Watch::default();
    let r = strip_on(&f.roots.meta, &[sync], &watch);
    assert!(
        r.complete && r.skipped.is_empty() && r.unlisted.is_empty(),
        "{r:?}"
    );
    assert_eq!((r.known, r.unchanged, r.rewritten), (1, 0, 0), "{r:?}");
    assert!(
        watch
            .0
            .into_inner()
            .unwrap()
            .iter()
            .all(|(_, p, _)| p != &clean)
    );
    assert_eq!(names(&dir), before_held);
    drop(held);
}

#[test]
fn a_write_protected_drive_with_everything_known_clean_completes_the_walk() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let dir = sync.join("Clean");
    put(
        &dir,
        "vault.slv.json",
        &strip(&with_hello("clean")).unwrap(),
    );
    assert!(strip_on(&f.roots.meta, std::slice::from_ref(&sync), &StdFs).complete);
    let ro = ReadOnly::default();
    let r = strip_on(&f.roots.meta, std::slice::from_ref(&sync), &ro);
    assert!(
        r.complete && r.unlisted.is_empty() && r.failed.is_empty(),
        "{r:?}"
    );
    assert_eq!((r.known, r.rewritten), (1, 0), "{r:?}");
    assert_eq!(*ro.0.lock().unwrap(), 1, "only the marker is read");
    assert!(!dir.join(VAULT_LOCK).exists() || cfg!(not(windows)));
    // A folder that does need work still reports when it cannot be locked.
    let raw = put(&sync.join("Raw"), "vault.slv.json", &with_hello("raw"));
    let held = hold(&sync.join("Raw").join(VAULT_LOCK));
    let r = strip_on(&f.roots.meta, &[sync], &ro);
    assert!(!r.complete && holds_hello(&raw), "{r:?}");
    drop(held);
}

#[test]
fn a_lock_file_that_was_there_is_kept_as_it_was() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let dir = sync.join("Copied");
    let raw = put(&dir, "vault.slv.json", &with_hello("copied"));
    let lock = put(&dir, VAULT_LOCK, b"kept");
    let r = strip_on(&f.roots.meta, &[sync], &StdFs);
    assert!(r.complete && !holds_hello(&raw));
    assert_eq!(fs::read(&lock).unwrap(), b"kept");
}

#[test]
fn a_held_lock_in_the_archive_or_the_vault_job_folder_skips_it_and_keeps_the_marker_away() {
    let f = fx(TargetFsKind::ExFat);
    let marker = f.roots.meta.join("vault-strip.json");
    let job = archive::root(&f.roots.meta).join("Job");
    let archived = put(&job, "vault.slv.json", &with_hello("archived"));
    let held = hold(&job.join(VAULT_LOCK));
    let r = strip_on(&f.roots.meta, &[], &StdFs);
    assert!(holds_hello(&archived) && !r.complete && !marker.exists());
    assert_eq!(r.skipped, [job.display().to_string()]);
    drop(held);
    let r = strip_on(&f.roots.meta, &[], &StdFs);
    assert!(!holds_hello(&archived) && r.complete && marker.exists());
    // The Vault job's own folder follows the same rule.
    let copies = f.roots.meta.join("vault");
    fs::create_dir_all(&copies).unwrap();
    let held = hold(&copies.join(VAULT_LOCK));
    let r = strip_on(&f.roots.meta, &[], &StdFs);
    assert!(!r.complete && r.skipped == [copies.display().to_string()]);
    drop(held);
    assert!(strip_on(&f.roots.meta, &[], &StdFs).complete);
}
