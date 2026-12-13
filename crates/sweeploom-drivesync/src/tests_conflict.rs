//! I.1 B 4, 6b-6e, 10: conflicts, first run into an existing folder, DST on FAT32, case-only
//! renames, no false conflicts after an interrupted run, missing or corrupt manifests.

use std::fs;

use crate::fs::StdFs;
use crate::manifest::{self, Origin};
use crate::report::Outcome;
use crate::tests_util::{FlakyFs, Fx, fx};
use crate::types::{Action, ConflictRule, Job, Mode, ReviewReason, TargetFsKind};
use crate::walk::RelPath;

fn rel(s: &str) -> RelPath {
    RelPath(s.into())
}

/// `c.txt` synced, then changed on both sides.
fn both_changed(rule: ConflictRule) -> (Fx, Job) {
    let f = fx(TargetFsKind::Ntfs);
    f.put("c.txt", b"v1", 1);
    let mut job = f.job(Mode::Copy);
    job.conflict = rule;
    f.sync(&job, &StdFs);
    f.put("c.txt", b"source v2", 10);
    f.put_target("c.txt", b"drive v2", 20);
    (f, job)
}

fn drive_copy(f: &Fx) -> Option<(String, Vec<u8>)> {
    let name = f
        .names("")
        .into_iter()
        .find(|n| n.contains("(drive copy "))?;
    Some((name.clone(), f.target(&name).unwrap()))
}

#[test]
fn keep_both_renames_the_drive_copy_with_a_dated_name() {
    let (f, job) = both_changed(ConflictRule::KeepBoth);
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(
        p.actions,
        [Action::Conflict {
            rel: rel("c.txt"),
            resolution: ConflictRule::KeepBoth
        }]
    );
    assert_eq!((r.outcome, r.totals.conflicts), (Outcome::Done, 1));
    assert_eq!(f.target("c.txt").unwrap(), b"source v2");
    let (name, bytes) = drive_copy(&f).unwrap();
    assert_eq!(bytes, b"drive v2");
    let stamp = name
        .strip_prefix("c (drive copy ")
        .and_then(|s| s.strip_suffix(").txt"))
        .unwrap();
    let shape: String = stamp
        .chars()
        .map(|c| if c.is_ascii_digit() { '9' } else { c })
        .collect();
    assert_eq!(shape, "9999-99-99 9999");
}

#[test]
fn source_wins_archives_the_drive_copy() {
    let (f, job) = both_changed(ConflictRule::SourceWins);
    let (_, r) = f.sync(&job, &StdFs);
    assert_eq!(r.archived, 1);
    assert_eq!(f.target("c.txt").unwrap(), b"source v2");
    assert_eq!(f.archived()[0].1, b"drive v2");
    assert!(drive_copy(&f).is_none());
}

#[test]
fn skip_writes_nothing_and_reports_the_conflict() {
    let (f, job) = both_changed(ConflictRule::Skip);
    let (_, r) = f.sync(&job, &StdFs);
    assert_eq!(r.totals.conflicts, 1);
    assert_eq!(f.target("c.txt").unwrap(), b"drive v2");
    assert!(f.archived().is_empty() && drive_copy(&f).is_none());
    assert_eq!(
        f.plan(&job, &StdFs).unwrap().totals.conflicts,
        1,
        "still reported next time"
    );
}

#[test]
fn a_file_changed_only_on_the_drive_is_left_and_reported() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("c.txt", b"v1", 1);
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    f.put_target("c.txt", b"edited on the drive", 20);
    let p = f.plan(&job, &StdFs).unwrap();
    assert!(p.actions.is_empty());
    assert_eq!(p.warnings.len(), 1);
    assert_eq!(p.warnings[0].rel, Some(rel("c.txt")));
    assert!(p.warnings[0].text.contains("Changed on the drive"));
}

#[test]
fn a_first_run_into_an_existing_folder_never_loses_a_file() {
    for rule in [ConflictRule::KeepBoth, ConflictRule::SourceWins] {
        let f = fx(TargetFsKind::ExFat);
        f.put("x.txt", b"mine", 60);
        f.put("same.txt", b"equal", 7);
        f.put_target("x.txt", b"user's own", 50);
        f.put_target("same.txt", b"equal", 7);
        let mut job = f.job(Mode::Copy);
        job.keep_versions = false;
        job.conflict = rule;
        let flaky = FlakyFs::default();
        let (p, r) = f.sync(&job, &flaky);
        assert_eq!(
            p.actions,
            [Action::Conflict {
                rel: rel("x.txt"),
                resolution: rule
            }]
        );
        assert_eq!(r.outcome, Outcome::Done);
        assert_eq!(f.target("x.txt").unwrap(), b"mine");
        let kept = match rule {
            ConflictRule::KeepBoth => drive_copy(&f).unwrap().1,
            _ => f.archived()[0].1.clone(),
        };
        assert_eq!(kept, b"user's own");
        let same = f.roots.target.join("same.txt");
        assert!(
            !flaky.changed.lock().unwrap().contains(&same),
            "an equal file is adopted, not written"
        );
        let man = manifest::load(&StdFs, &f.roots.meta, &job.id).unwrap().man;
        assert_eq!(man.files["same.txt"].origin, Origin::Sync);
    }
}

#[test]
fn a_dst_shift_on_fat32_changes_nothing() {
    let f = fx(TargetFsKind::Fat32);
    for i in 0..5 {
        f.put(&format!("f{i}.txt"), b"same", i);
    }
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    let shifted = FlakyFs {
        mtime_shift: 3600,
        ..FlakyFs::default()
    };
    let p = f.plan(&job, &shifted).unwrap();
    assert!(
        p.actions.is_empty() && p.warnings.is_empty(),
        "{:?}",
        p.warnings
    );
    let r = crate::tests_util::run_with_hooks(
        &p,
        &job,
        &f.roots,
        &shifted,
        &crate::source::RealSource,
        &|_| {},
    );
    assert_eq!(
        (r.totals.copy_files, r.totals.update_files, r.archived),
        (0, 0, 0)
    );
    let off = FlakyFs {
        mtime_shift: 3597,
        ..FlakyFs::default()
    };
    let p = f.plan(&job, &off).unwrap();
    assert_eq!(
        p.warnings.len(),
        5,
        "a shift 3 s off the hour counts as changed on the drive"
    );
}

#[test]
fn a_case_only_rename_is_one_case_rename_and_no_delete() {
    for mode in [Mode::Copy, Mode::Mirror] {
        let mut f = fx(TargetFsKind::Ntfs);
        f.roots.case_insensitive = true;
        f.put("Foo.txt", b"content", 3);
        let job = f.job(mode);
        f.sync(&job, &StdFs);
        f.sync(&job, &StdFs);
        fs::rename(f.src.join("Foo.txt"), f.src.join("tmp.txt")).unwrap();
        fs::rename(f.src.join("tmp.txt"), f.src.join("foo.txt")).unwrap();
        let (p, r) = f.sync(&job, &StdFs);
        let rename = Action::CaseRename {
            from: rel("Foo.txt"),
            to: rel("foo.txt"),
        };
        assert_eq!(p.actions, [rename], "{mode:?}");
        assert_eq!(r.outcome, Outcome::Done);
        assert_eq!(f.names(""), ["foo.txt"]);
        assert_eq!(f.target("foo.txt").unwrap(), b"content");
        assert!(f.archived().is_empty());
    }
}

#[test]
fn an_interrupted_run_leaves_no_false_conflicts() {
    let f = fx(TargetFsKind::Ntfs);
    for i in 0..700 {
        f.put(&format!("f{i:03}.txt"), format!("v1 {i}").as_bytes(), 1);
    }
    let job = f.job(Mode::Copy);
    let crash = FlakyFs {
        swap_after_places: Some(700),
        ..FlakyFs::default()
    };
    let (_, r) = f.sync(&job, &crash);
    assert_eq!(r.outcome, Outcome::DriveRemoved);
    let text = fs::read(
        f.roots
            .meta
            .join("jobs")
            .join(&job.id)
            .join("manifest.json"),
    )
    .unwrap();
    let flushed: manifest::Manifest = serde_json::from_slice(&text).unwrap();
    assert_eq!(flushed.files.len(), 500, "flushed every 500 files");
    for i in 600..620 {
        f.put(&format!("f{i:03}.txt"), format!("v2 {i}").as_bytes(), 9);
    }
    let p = f.plan(&job, &StdFs).unwrap();
    assert_eq!(
        p.totals.conflicts,
        0,
        "{:?}",
        p.actions
            .iter()
            .find(|a| matches!(a, Action::Conflict { .. }))
    );
    assert_eq!(p.totals.update_files, 20);
    assert_eq!(p.totals.copy_files, 0);
    f.sync(&job, &StdFs);
    assert!(!f.names("").iter().any(|n| n.contains("drive copy")));
}

#[test]
fn a_missing_manifest_gives_mirror_a_review_and_copy_forced_versions() {
    let f = fx(TargetFsKind::Ntfs);
    f.put("a.txt", b"a1", 1);
    f.put("b.txt", b"b1", 1);
    let job = f.job(Mode::Mirror);
    f.sync(&job, &StdFs);
    f.sync(&job, &StdFs);
    fs::remove_dir_all(f.roots.meta.join("jobs")).unwrap();
    fs::remove_file(f.src.join("b.txt")).unwrap();
    let p = f.plan(&job, &StdFs).unwrap();
    assert_eq!(p.review, Some(ReviewReason::ManifestMissing));
    assert!(
        !p.actions.iter().any(|a| matches!(a, Action::Delete { .. })),
        "no deletes without a complete manifest"
    );

    let mut copy = f.job(Mode::Copy);
    copy.id = "j-copy".into();
    copy.keep_versions = false;
    copy.conflict = ConflictRule::SourceWins;
    f.sync(&copy, &StdFs);
    let path = f
        .roots
        .meta
        .join("jobs")
        .join("j-copy")
        .join("manifest.json");
    fs::write(&path, b"{ damaged").unwrap();
    f.put("a.txt", b"a2", 5);
    let (p, r) = f.sync(&copy, &StdFs);
    assert!(p.warnings.iter().any(|w| w.text.contains("damaged")));
    assert_eq!(
        p.actions,
        [Action::Conflict {
            rel: rel("a.txt"),
            resolution: ConflictRule::SourceWins
        }]
    );
    assert_eq!(r.archived, 1, "keep_versions is forced after a rebuild");
    assert_eq!(f.archived().iter().filter(|(_, b)| b == b"a1").count(), 1);
}
