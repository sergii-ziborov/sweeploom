//! I.1 B 9: the data-loss rules of B.4.8, one test each (pruning: `archive.rs`; the vault job:
//! `tests_vault.rs`; #13 and #14: `tests_conflict.rs`).

use std::fs;
use std::sync::atomic::AtomicBool;

use crate::fs::StdFs;
use crate::plan::plan_with;
use crate::report::Outcome;
use crate::run::run_with;
use crate::source::RealSource;
use crate::tests_util::{FakeSource, FlakyFs, Fx, fx, run_with_hooks};
use crate::types::{Action, ConflictRule, Mode, ReviewReason, SkipReason, TargetFsKind};
use crate::walk::RelPath;
use crate::{RunHooks, SyncError, manifest};

fn mirrored(f: &Fx, n: usize) -> crate::types::Job {
    for i in 0..n {
        f.put(&format!("f{i:03}.txt"), b"v1", 1);
    }
    let job = f.job(Mode::Mirror);
    f.sync(&job, &StdFs);
    f.sync(&job, &StdFs);
    job
}

#[test]
fn rule_1_nothing_is_written_outside_the_job_folder_and_meta() {
    let f = fx(TargetFsKind::Ntfs);
    let mut job = mirrored(&f, 3);
    job.conflict = ConflictRule::KeepBoth;
    let jd = f.roots.meta.join("jobs").join(&job.id);
    let text = fs::read_to_string(jd.join("manifest.json")).unwrap();
    let planted = text.replacen(
        "\"files\":{",
        "\"files\":{\"../../evil.txt\":{\"src\":[1,1],\"dst\":[1,1],\"origin\":\"sync\"},",
        1,
    );
    fs::write(jd.join("manifest.json"), planted).unwrap();
    f.put("f000.txt", b"v2", 2);
    f.put_target("f001.txt", b"x", 9);
    f.put("f001.txt", b"y", 9);
    fs::remove_file(f.src.join("f002.txt")).unwrap();
    let flaky = FlakyFs::default();
    let p = f.plan(&job, &flaky).unwrap();
    assert!(
        p.warnings
            .iter()
            .any(|w| w.text.contains("outside the job folder")),
        "the planted `..` is rejected"
    );
    let r = run_with_hooks(&p, &job, &f.roots, &flaky, &RealSource, &|_| {});
    assert_eq!(r.outcome, Outcome::Done);
    for path in flaky.changed.lock().unwrap().iter() {
        assert!(
            path.starts_with(&f.roots.target) || path.starts_with(&f.roots.meta),
            "{path:?}"
        );
    }
    assert!(!f.vol.join("evil.txt").exists() && !f.vol.parent().unwrap().join("evil.txt").exists());
    job.target = "..\\x".into();
    assert!(matches!(
        f.plan(&job, &StdFs),
        Err(SyncError::InvalidConfig(_))
    ));
}

#[test]
fn rule_3_symlinks_and_junctions_are_never_followed() {
    let f = fx(TargetFsKind::Ntfs);
    let outside = f.vol.parent().unwrap().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"s").unwrap();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(&outside, f.src.join("link"));
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside, f.src.join("link"));
    if let Err(e) = made {
        eprintln!("symlinks are not permitted here ({e}); rule 3 test skipped");
        return;
    }
    f.put("a.txt", b"a", 1);
    let job = f.job(Mode::Copy);
    let (p, _) = f.sync(&job, &StdFs);
    let link = Action::Skip {
        rel: RelPath("link".into()),
        reason: SkipReason::Symlink,
    };
    assert!(p.actions.contains(&link));
    assert_eq!(f.names(""), ["a.txt"]);
}

#[test]
fn rule_4_an_identity_change_before_the_delete_phase_deletes_nothing() {
    let f = fx(TargetFsKind::ExFat);
    fs::write(f.roots.meta.join("drive.json"), b"{\"marker\":\"one\"}").unwrap();
    let job = mirrored(&f, 3);
    fs::remove_file(f.src.join("f001.txt")).unwrap();
    let p = f.plan(&job, &StdFs).unwrap();
    assert!(p.actions.contains(&Action::Delete {
        rel: RelPath("f001.txt".into())
    }));
    let marker = f.roots.meta.join("drive.json");
    let swap = |_p| {
        let _ = fs::write(&marker, b"{\"marker\":\"two\"}");
    };
    let r = run_with_hooks(&p, &job, &f.roots, &StdFs, &RealSource, &swap);
    assert!(
        matches!(r.outcome, Outcome::Failed(ref t) if t.contains("nothing was deleted")),
        "{:?}",
        r.outcome
    );
    assert_eq!(f.target("f001.txt").unwrap(), b"v1");
    assert!(f.archived().is_empty());
}

#[test]
fn rule_5_and_6_unreadable_folders_protect_their_subtree() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("locked/inner.txt", b"i", 1);
    let job = mirrored(&f, 2);
    let mut src = FakeSource::new();
    src.deny = vec!["locked".into()];
    let p = plan_with(&job, &f.roots, &StdFs, &src, &AtomicBool::new(false)).unwrap();
    assert!(p.actions.iter().any(|a| matches!(a, Action::Skip { rel, reason: SkipReason::Unreadable(_) } if rel.0 == "locked")));
    assert!(
        !p.actions.iter().any(|a| matches!(a, Action::Delete { .. })),
        "{:?}",
        p.actions
    );
}

#[test]
fn rule_5_deletes_wait_for_every_copy_to_succeed() {
    let f = fx(TargetFsKind::Ntfs);
    let job = mirrored(&f, 3);
    fs::remove_file(f.src.join("f000.txt")).unwrap();
    f.put("f001.txt", &vec![5u8; 4096], 4);
    let flaky = FlakyFs {
        fail_write_after: Some(100),
        ..FlakyFs::default()
    };
    let (p, r) = f.sync(&job, &flaky);
    assert!(p.actions.iter().any(|a| matches!(a, Action::Delete { .. })));
    assert_eq!(r.outcome, Outcome::DoneWithErrors);
    assert_eq!(
        f.target("f000.txt").unwrap(),
        b"v1",
        "no delete after a failed copy"
    );
}

#[test]
fn rule_7_a_missing_source_fails_without_writes() {
    let f = fx(TargetFsKind::Ntfs);
    let mut job = f.job(Mode::Mirror);
    job.source = crate::types::Source::Folder(f.src.join("gone"));
    let flaky = FlakyFs::default();
    assert!(matches!(
        f.plan(&job, &flaky),
        Err(SyncError::SourceMissing)
    ));
    let empty = crate::types::Plan {
        job: job.id.clone(),
        actions: Vec::new(),
        totals: Default::default(),
        warnings: Vec::new(),
        review: None,
    };
    let now = crate::tests_util::now;
    let hooks = RunHooks {
        progress: &|_| {},
        verify_vault: None,
        prepare_vault: None,
        now: &now,
    };
    let r = run_with(
        &empty,
        &job,
        &f.roots,
        &flaky,
        &RealSource,
        &hooks,
        &AtomicBool::new(false),
    );
    assert!(matches!(r, Err(SyncError::SourceMissing)));
    assert!(flaky.changed.lock().unwrap().is_empty());
}

#[test]
fn rule_8_an_empty_or_shrunken_source_needs_review() {
    let f = fx(TargetFsKind::Ntfs);
    let job = mirrored(&f, 10);
    for i in 0..6 {
        fs::remove_file(f.src.join(format!("f{i:03}.txt"))).unwrap();
    }
    let p = f.plan(&job, &StdFs).unwrap();
    assert_eq!(
        p.review,
        Some(ReviewReason::ManyDeletes { files: 6, pct: 60 })
    );
    for i in 6..10 {
        fs::remove_file(f.src.join(format!("f{i:03}.txt"))).unwrap();
    }
    assert_eq!(
        f.plan(&job, &StdFs).unwrap().review,
        Some(ReviewReason::EmptySource)
    );
}

#[test]
fn rule_9_many_changes_need_review() {
    let f = fx(TargetFsKind::Ntfs);
    let job = mirrored(&f, 100);
    for i in 0..29 {
        f.put(&format!("f{i:03}.txt"), b"v2", 3);
    }
    assert_eq!(f.plan(&job, &StdFs).unwrap().review, None);
    for i in 29..60 {
        f.put(&format!("f{i:03}.txt"), b"v2", 3);
    }
    let p = f.plan(&job, &StdFs).unwrap();
    assert_eq!(
        p.review,
        Some(ReviewReason::ManyChanges { files: 60, pct: 60 })
    );
}

#[test]
fn rule_10_source_and_target_must_not_contain_each_other() {
    let f = fx(TargetFsKind::Ntfs);
    let mut job = f.job(Mode::Copy);
    job.source = crate::types::Source::Folder(f.roots.target.join("inner"));
    fs::create_dir_all(f.roots.target.join("inner")).unwrap();
    assert!(matches!(
        f.plan(&job, &StdFs),
        Err(SyncError::InvalidConfig(_))
    ));
    let mut inside = fx(TargetFsKind::Ntfs);
    inside.roots.target = inside.src.join("Sync").join("Work");
    inside.roots.meta = inside.src.join(".sweeploom-sync");
    let err = inside.plan(&inside.job(Mode::Copy), &StdFs).unwrap_err();
    assert!(
        matches!(err, SyncError::InvalidConfig(ref t) if t.contains("contain")),
        "{err}"
    );
    let loaded = manifest::load(&StdFs, &inside.roots.meta, "j-work").unwrap();
    assert!(loaded.man.files.is_empty());
}

#[test]
fn cloud_placeholders_are_skipped_unless_asked_for() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("online.docx", b"cloud", 1);
    f.put("local.txt", b"here", 1);
    let mut src = FakeSource::new();
    src.cloud = vec!["online.docx".into()];
    let mut job = f.job(Mode::Copy);
    let p = plan_with(&job, &f.roots, &StdFs, &src, &AtomicBool::new(false)).unwrap();
    let cloud = Action::Skip {
        rel: RelPath("online.docx".into()),
        reason: SkipReason::CloudOnly,
    };
    assert!(p.actions.contains(&cloud));
    job.cloud_files = true;
    let p = plan_with(&job, &f.roots, &StdFs, &src, &AtomicBool::new(false)).unwrap();
    assert_eq!(p.totals.copy_files, 2);
}
