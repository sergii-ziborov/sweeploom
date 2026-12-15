//! What the arrival strip finds on every arrival: a vault folder an older folder job copied with
//! its lock file, raw copies put on the drive after a complete walk, a folder that stopped being
//! live. A folder that cannot be listed or is in use keeps the walk incomplete.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::fs::{Entry, Meta, StdFs, TargetFs, WriteSync};
use crate::tests_util::{Fx, fx};
use crate::tests_vault_strip::{PLANTED, strip, strip_on, with_hello};
use crate::types::{Action, Mode, TargetFsKind};
use crate::vault_strip_lock::hold;
use crate::{StripReport, StripScope, strip_vault_copies};

fn holds_hello(path: &Path) -> bool {
    String::from_utf8_lossy(&fs::read(path).unwrap()).contains(PLANTED)
}

fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn marker(f: &Fx) -> PathBuf {
    f.roots.meta.join("vault-strip.json")
}

fn strip_live(f: &Fx, folders: &[PathBuf], live: &[PathBuf], fs: &dyn TargetFs) -> StripReport {
    let cancel = AtomicBool::new(false);
    let scope = StripScope {
        folders,
        live,
        cancel: &cancel,
    };
    strip_vault_copies(&f.roots.meta, &scope, fs, &strip).unwrap()
}

#[test]
fn a_vault_folder_a_folder_job_copied_with_its_lock_is_stripped() {
    let f = fx(TargetFsKind::ExFat);
    let copied = f.vol.join("Sync").join("Old job").join("SweepLoom");
    let raw = put(&copied, "vault.slv.json", &with_hello("copied"));
    put(&copied, "VAULT.SLV.LOCK", b"");
    let r = strip_on(&f.roots.meta, &[f.vol.join("Sync")], &StdFs);
    assert!(!holds_hello(&raw), "a lock nobody holds is only a file");
    assert_eq!((r.rewritten, r.skipped.len()), (1, 0));
    assert!(r.complete && marker(&f).exists());
}

#[test]
fn a_held_lock_keeps_the_folder_and_the_marker_waits_for_the_next_arrival() {
    let f = fx(TargetFsKind::ExFat);
    let busy = f.vol.join("Sync").join("Shared").join("SweepLoom");
    let live = put(&busy, "vault.slv.json", &with_hello("busy"));
    let held = hold(&busy.join("vault.slv.lock"));
    let folders = [f.vol.join("Sync")];
    let r = strip_on(&f.roots.meta, &folders, &StdFs);
    assert!(holds_hello(&live) && !r.complete && !marker(&f).exists());
    assert_eq!(r.skipped.len(), 1);
    drop(held);
    let r = strip_on(&f.roots.meta, &folders, &StdFs);
    assert!(!holds_hello(&live) && r.complete && r.skipped.is_empty());
}

#[test]
fn a_folder_job_never_copies_or_touches_the_vault_lock() {
    let f = fx(TargetFsKind::ExFat);
    f.put("notes.txt", b"n", 10);
    f.put("SweepLoom/vault.slv.lock", b"", 10);
    f.put("SweepLoom/other.txt", b"o", 10);
    let job = f.job(Mode::Mirror);
    f.sync(&job, &StdFs);
    assert_eq!(f.names("SweepLoom"), ["other.txt"]);
    // One an older version copied: never compared, replaced, deleted or archived.
    f.put_target("SweepLoom/Vault.slv.lock", b"old", 5);
    f.put_target("vault.slv.lock", b"old", 5);
    let p = f.plan(&job, &StdFs).unwrap();
    let named = |a: &Action| match a {
        Action::Copy { rel, .. }
        | Action::Update { rel, .. }
        | Action::Conflict { rel, .. }
        | Action::Delete { rel } => rel.file_name().eq_ignore_ascii_case("vault.slv.lock"),
        _ => false,
    };
    assert!(!p.actions.iter().any(named), "{:?}", p.actions);
    f.sync(&job, &StdFs);
    assert_eq!(
        f.target("SweepLoom/Vault.slv.lock").as_deref(),
        Some(&b"old"[..])
    );
    assert_eq!(f.target("vault.slv.lock").as_deref(), Some(&b"old"[..]));
    assert!(f.archived().iter().all(|(rel, _)| !rel.ends_with(".lock")));
}

#[test]
fn copies_put_on_the_drive_later_and_former_live_folders_are_found() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let vault = sync.join("Docs").join("Vault");
    let live = put(&vault, "vault.slv.json", &with_hello("live"));
    let folders = [sync.clone()];
    let r = strip_live(&f, &folders, std::slice::from_ref(&vault), &StdFs);
    assert!(
        r.complete && holds_hello(&live),
        "this PC's live folder is left alone"
    );
    // An older SweepLoom on another PC copies a raw vault file after the complete walk.
    let late = put(&sync.join("Work"), "vault.slv.json", &with_hello("late"));
    let r = strip_live(&f, &folders, std::slice::from_ref(&vault), &StdFs);
    assert!(!holds_hello(&late) && holds_hello(&live));
    assert_eq!(r.rewritten, 1);
    // The vault moved off the drive: its old folder is checked like any other.
    let r = strip_live(&f, &folders, &[], &StdFs);
    assert!(!holds_hello(&live));
    assert_eq!((r.rewritten, r.known), (1, 1));
}

/// `StdFs` that cannot list one folder.
struct Unlistable(PathBuf);

impl TargetFs for Unlistable {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        StdFs.create_part(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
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
        if path == self.0 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        }
        StdFs.read_dir(path)
    }
    fn free_space(&self, path: &Path) -> io::Result<u64> {
        StdFs.free_space(path)
    }
    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()> {
        StdFs.set_mtime(path, mtime)
    }
}

#[test]
fn a_folder_that_cannot_be_listed_is_reported_and_the_walk_is_not_complete() {
    let f = fx(TargetFsKind::ExFat);
    let sync = f.vol.join("Sync");
    let shut = sync.join("Shut");
    let hidden = put(&shut, "vault.slv.json", &with_hello("hidden"));
    let open = put(&sync.join("Open"), "vault.slv.json", &with_hello("open"));
    let r = strip_live(
        &f,
        std::slice::from_ref(&sync),
        &[],
        &Unlistable(shut.clone()),
    );
    assert!(!holds_hello(&open) && holds_hello(&hidden));
    assert_eq!(r.unlisted.len(), 1, "{:?}", r.unlisted);
    assert!(r.unlisted[0].0.contains("Shut"));
    assert!(!r.complete && !marker(&f).exists());
    let r = strip_on(&f.roots.meta, &[sync], &StdFs);
    assert!(r.complete && !holds_hello(&hidden) && marker(&f).exists());
    assert_eq!(
        strip(&fs::read(&hidden).unwrap()).unwrap(),
        fs::read(&hidden).unwrap()
    );
}
