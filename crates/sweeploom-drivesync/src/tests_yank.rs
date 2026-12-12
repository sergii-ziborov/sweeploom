//! I.1 B 6, 6a, 7: a yank mid-file, a yank between archive and rename, `ReplaceFileW`-style
//! replacement, a volume swap mid-run, ENOSPC mid-run.

use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::time::SystemTime;

use crate::fs::{Entry, Meta, StdFs, TargetFs, WriteSync};
use crate::manifest;
use crate::names::PART_SUFFIX;
use crate::report::Outcome;
use crate::tests_util::{FlakyFs, Fx, fx};
use crate::types::{Mode, TargetFsKind};

fn parts(f: &Fx) -> Vec<String> {
    f.names("")
        .into_iter()
        .filter(|n| n.ends_with(PART_SUFFIX))
        .collect()
}

fn listed(f: &Fx, key: &str) -> bool {
    let man = manifest::load(&StdFs, &f.roots.meta, "j-work").unwrap().man;
    man.files.contains_key(key)
}

#[test]
fn a_failure_mid_file_leaves_no_partial_final_file() {
    let f = fx(TargetFsKind::ExFat);
    let big = vec![42u8; 3 * 1024 * 1024];
    f.put("a.bin", &big, 1);
    let job = f.job(Mode::Copy);
    let flaky = FlakyFs {
        fail_write_after: Some(1536 * 1024),
        ..FlakyFs::default()
    };
    let (_, r) = f.sync(&job, &flaky);
    assert_eq!(r.outcome, Outcome::DoneWithErrors);
    assert_eq!(r.errors.len(), 1);
    assert!(
        f.target("a.bin").is_none(),
        "no final file with partial content"
    );
    assert!(!listed(&f, "a.bin"), "the manifest does not list it");
    let (_, r) = f.sync(&job, &StdFs);
    assert_eq!(r.outcome, Outcome::Done);
    assert_eq!(f.target("a.bin").unwrap(), big);
    assert!(parts(&f).is_empty());
}

#[test]
fn a_pulled_drive_leaves_a_part_file_that_the_next_run_removes() {
    let f = fx(TargetFsKind::ExFat);
    f.put("a.txt", b"complete content", 1);
    f.put_target(".a.txt.sweeploom-part", b"comp", 1);
    let job = f.job(Mode::Copy);
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(p.totals.copy_files, 1);
    assert_eq!(r.outcome, Outcome::Done);
    assert_eq!(f.target("a.txt").unwrap(), b"complete content");
    assert!(parts(&f).is_empty());
}

#[test]
fn a_yank_between_archive_and_rename_is_finished_once_by_the_next_plan() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("a.txt", b"old bytes", 1);
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    f.put("a.txt", b"new bytes!", 2);
    let split = FlakyFs {
        split_replace: true,
        ..FlakyFs::default()
    };
    let (_, r) = f.sync(&job, &split);
    assert_eq!(r.outcome, Outcome::DriveRemoved);
    assert!(f.target("a.txt").is_none(), "the gap: no final file");
    assert_eq!(parts(&f), [".a.txt.sweeploom-part"]);
    let p = f.plan(&job, &StdFs).unwrap();
    assert!(
        p.actions.is_empty(),
        "the part was renamed into place: {:?}",
        p.actions
    );
    assert_eq!(f.target("a.txt").unwrap(), b"new bytes!");
    assert!(parts(&f).is_empty());
    assert!(listed(&f, "a.txt"));
    assert!(f.plan(&job, &StdFs).unwrap().actions.is_empty());
    let archived = f.archived();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].1, b"old bytes");
}

/// A `ReplaceFileW` stand-in: the final name always exists (hard link, then rename over).
#[derive(Default)]
struct ReplaceFs {
    gaps: Mutex<usize>,
    replaced: Mutex<usize>,
    stray_renames: Mutex<Vec<String>>,
}

impl TargetFs for ReplaceFs {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        StdFs.create_part(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let name = from.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(PART_SUFFIX) {
            self.stray_renames.lock().unwrap().push(name);
        }
        StdFs.rename(from, to)
    }
    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
        std::fs::hard_link(final_, backup)?;
        *self.gaps.lock().unwrap() += usize::from(!final_.exists());
        std::fs::rename(part, final_)?;
        *self.gaps.lock().unwrap() += usize::from(!final_.exists());
        *self.replaced.lock().unwrap() += 1;
        Ok(())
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
}

#[test]
fn with_replace_file_the_final_name_never_disappears() {
    let f = fx(TargetFsKind::Ntfs);
    for i in 0..4 {
        f.put(&format!("f{i}.txt"), b"v1", 1);
    }
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    for i in 0..4 {
        f.put(&format!("f{i}.txt"), b"v2", 2);
    }
    let fs = ReplaceFs::default();
    let (_, r) = f.sync(&job, &fs);
    assert_eq!(
        (r.outcome, r.totals.update_files),
        (Outcome::Done, 4),
        "{:?}",
        r.errors
    );
    assert_eq!(*fs.replaced.lock().unwrap(), 4);
    assert_eq!(*fs.gaps.lock().unwrap(), 0);
    let stray = fs.stray_renames.lock().unwrap();
    assert!(
        stray.is_empty(),
        "no separate final-to-archive rename: {stray:?}"
    );
    assert_eq!(f.archived().len(), 4);
}

#[test]
fn a_volume_swap_mid_run_ends_drive_removed_and_writes_nowhere_else() {
    let f = fx(TargetFsKind::ExFat);
    for i in 0..30 {
        f.put(&format!("d{}/f{i:02}.txt", i % 3), b"data", 1);
    }
    let job = f.job(Mode::Copy);
    let swap = FlakyFs {
        swap_after_places: Some(10),
        ..FlakyFs::default()
    };
    let (_, r) = f.sync(&job, &swap);
    assert_eq!(r.outcome, Outcome::DriveRemoved);
    assert!(r.totals.copy_files < 30);
    let changed = swap.changed.lock().unwrap();
    assert!(!changed.is_empty());
    for path in changed.iter() {
        assert!(
            path.starts_with(&f.roots.target) || path.starts_with(&f.roots.meta),
            "{path:?}"
        );
    }
    let (_, r) = f.sync(&job, &StdFs);
    assert_eq!((r.outcome, r.totals.conflicts), (Outcome::Done, 0));
    assert!(
        std::fs::read_dir(&f.vol).unwrap().count() == 2,
        "only Sync and .sweeploom-sync"
    );
}

#[test]
fn enospc_mid_run_removes_the_part_file_and_stops() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("a.bin", &[1u8; 4096], 1);
    f.put("b.bin", &[2u8; 4096], 2);
    let job = f.job(Mode::Copy);
    let full = FlakyFs {
        fail_write_after: Some(5000),
        write_error: Some(io::ErrorKind::StorageFull),
        ..FlakyFs::default()
    };
    let (_, r) = f.sync(&job, &full);
    assert!(
        matches!(r.outcome, Outcome::NoSpace { .. }),
        "{:?}",
        r.outcome
    );
    assert!(parts(&f).is_empty());
    assert_eq!(f.target("a.bin").unwrap(), vec![1u8; 4096]);
    assert!(f.target("b.bin").is_none());
}
