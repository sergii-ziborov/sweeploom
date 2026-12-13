//! I.1 B: copy, update, Copy never deletes, Mirror into the archive, dry run equals run,
//! excludes, free space, limits.

use std::cell::Cell;
use std::fs;
use std::sync::atomic::AtomicBool;

use crate::fs::StdFs;
use crate::plan::plan_with;
use crate::report::Outcome;
use crate::source::RealSource;
use crate::tests_util::{FakeSource, FlakyFs, fx, run_with_hooks, t};
use crate::types::{Action, Mode, ReviewReason, SkipReason, TargetFsKind};
use crate::walk::RelPath;
use crate::{SyncError, manifest};

fn rel(s: &str) -> RelPath {
    RelPath(s.into())
}

#[test]
fn copy_new_skip_unchanged_update_changed_and_copy_never_deletes() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("a.txt", b"one", 1);
    f.put("d/b.txt", b"two", 2);
    let job = f.job(Mode::Copy);
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(p.review, None);
    assert_eq!(r.outcome, Outcome::Done);
    assert_eq!((r.totals.copy_files, r.totals.copy_bytes), (2, 6));
    assert_eq!(f.target("a.txt").unwrap(), b"one");
    assert_eq!(f.target("d/b.txt").unwrap(), b"two");
    assert!(
        f.plan(&job, &StdFs).unwrap().actions.is_empty(),
        "unchanged files are skipped"
    );

    f.put("a.txt", b"ONE!", 5);
    fs::remove_file(f.src.join("d").join("b.txt")).unwrap();
    let (p, r) = f.sync(&job, &StdFs);
    let update = Action::Update {
        rel: rel("a.txt"),
        size: 4,
        mtime: t(5),
        archive: true,
    };
    assert_eq!(p.actions, [update]);
    assert_eq!(r.totals.update_files, 1);
    assert_eq!(f.target("a.txt").unwrap(), b"ONE!");
    assert_eq!(f.target("d/b.txt").unwrap(), b"two", "Copy never deletes");
    let archived = f.archived();
    assert_eq!(archived.len(), 1);
    assert!(archived[0].0.ends_with("/Work ~j-work/a.txt"));
    assert_eq!(archived[0].1, b"one");
}

#[test]
fn mirror_moves_deleted_files_into_the_archive() {
    let f = fx(TargetFsKind::ExFat);
    for (i, name) in ["a.txt", "b.txt", "c.txt"].iter().enumerate() {
        f.put(name, name.as_bytes(), i as u64);
    }
    let job = f.job(Mode::Mirror);
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(p.review, Some(ReviewReason::ManifestMissing));
    assert_eq!(r.outcome, Outcome::Done);
    let (p, _) = f.sync(&job, &StdFs);
    assert_eq!(p.review, Some(ReviewReason::FirstMirror));
    assert!(p.actions.is_empty());

    fs::remove_file(f.src.join("b.txt")).unwrap();
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(p.review, None);
    assert_eq!(p.actions, [Action::Delete { rel: rel("b.txt") }]);
    assert_eq!(
        (r.outcome, r.totals.delete_files, r.archived),
        (Outcome::Done, 1, 1)
    );
    assert_eq!(f.names(""), ["a.txt", "c.txt"]);
    let archived = f.archived();
    assert_eq!(archived.len(), 1, "moved, never unlinked");
    assert!(archived[0].0.ends_with("/Work ~j-work/b.txt"));
    assert_eq!(archived[0].1, b"b.txt");
    assert!(
        r.archive_dir
            .unwrap()
            .starts_with(f.roots.meta.join("archive"))
    );
}

#[test]
fn the_dry_run_matches_the_run() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("keep.txt", b"k", 1);
    f.put("upd.txt", b"u1", 1);
    f.put("both.txt", b"b1", 1);
    f.put("drive.txt", b"d1", 1);
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    f.put("new/x.txt", b"x", 2);
    f.put("upd.txt", b"u2", 2);
    f.put("both.txt", b"b2", 2);
    f.put_target("both.txt", b"B2", 3);
    f.put_target("drive.txt", b"D2", 3);
    let calls = Cell::new(0);
    let p = f.plan(&job, &StdFs).unwrap();
    let progress = |_p| calls.set(calls.get() + 1);
    let r = run_with_hooks(&p, &job, &f.roots, &StdFs, &RealSource, &progress);
    assert_eq!(r.totals, p.totals);
    assert_eq!(
        (
            p.totals.copy_files,
            p.totals.update_files,
            p.totals.conflicts
        ),
        (1, 1, 1)
    );
    assert!(p.warnings.iter().any(|w| w.rel == Some(rel("drive.txt"))));
    assert!(calls.get() >= 3, "progress per file plus start and end");
    let again = f.plan(&job, &StdFs).unwrap();
    assert!(again.actions.is_empty(), "{:?}", again.actions);
}

#[test]
fn excluded_files_are_neither_copied_nor_deleted() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("keep.txt", b"k", 1);
    f.put("a.tmp", b"t", 1);
    f.put("cache/x.bin", b"x", 1);
    let mut job = f.job(Mode::Mirror);
    job.excludes = vec!["*.tmp".into(), "cache/".into()];
    f.sync(&job, &StdFs);
    f.sync(&job, &StdFs);
    assert_eq!(f.names(""), ["keep.txt"]);
    f.put_target("junk.TMP", b"j", 1);
    let p = f.plan(&job, &StdFs).unwrap();
    let skipped: Vec<_> = p
        .actions
        .iter()
        .filter(|a| {
            matches!(
                a,
                Action::Skip {
                    reason: SkipReason::Excluded,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(skipped.len(), 2);
    let deletes = p.actions.iter().any(|a| matches!(a, Action::Delete { .. }));
    assert_eq!(
        deletes,
        !cfg!(windows),
        "an excluded target file is never deleted on Windows"
    );
}

#[test]
fn too_little_free_space_fails_before_any_write() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("a.txt", &[7u8; 1000], 1);
    let flaky = FlakyFs {
        free: Some(10),
        ..FlakyFs::default()
    };
    let err = f.plan(&f.job(Mode::Copy), &flaky).unwrap_err();
    assert!(
        matches!(err, SyncError::NoSpace { free: 10, needed } if needed == 1000 + 64 * 1024 * 1024)
    );
    assert!(flaky.changed.lock().unwrap().is_empty());
    assert!(f.names("").is_empty());
}

#[test]
fn limits_fat32_size_invalid_names_and_case_collisions() {
    let mut f = fx(TargetFsKind::Fat32);
    f.roots.case_insensitive = true;
    f.put("A.txt", b"a", 1);
    let mut src = FakeSource::new();
    src.extra = vec![
        ("big.iso".into(), 4 * 1024 * 1024 * 1024),
        ("CON".into(), 1),
        ("a.txt".into(), 1),
        ("almost.iso".into(), 4 * 1024 * 1024 * 1024 - 1),
    ];
    let job = f.job(Mode::Copy);
    let p = plan_with(&job, &f.roots, &StdFs, &src, &AtomicBool::new(false)).unwrap();
    let skip = |name: &str| {
        p.actions.iter().find_map(|a| match a {
            Action::Skip { rel, reason } if rel.0 == name => Some(reason.clone()),
            _ => None,
        })
    };
    assert_eq!(skip("big.iso"), Some(SkipReason::TooLargeForFs));
    assert_eq!(skip("CON"), Some(SkipReason::NameInvalidOnTarget));
    assert_eq!(skip("a.txt"), Some(SkipReason::CaseCollision));
    assert_eq!(skip("A.txt"), None);
    assert_eq!(skip("almost.iso"), None);
    assert_eq!(p.totals.skipped, 3);
    let loaded = manifest::load(&StdFs, &f.roots.meta, &job.id).unwrap();
    assert!(loaded.man.files.is_empty(), "planning wrote no manifest");
}
