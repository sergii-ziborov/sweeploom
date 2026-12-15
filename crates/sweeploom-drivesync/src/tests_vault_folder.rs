//! A folder job never writes a vault file, and the vault files an older version put on the drive
//! (job folders, archive, part files) lose their Hello slots on arrival. The strip is the
//! stand-in of `tests_vault_strip`.

use std::fs;

use crate::Outcome;
use crate::archive;
use crate::fs::StdFs;
use crate::manifest;
use crate::names::part_name;
use crate::plan::VAULT_LEFT_OUT;
use crate::tests_util::{Fx, fx, t};
use crate::tests_vault_strip::{leaks, strip, strip_on, vault_dir, with_hello};
use crate::types::{Action, Mode, TargetFsKind};
use crate::walk::RelPath;

const VAULT_NAMES: [&str; 4] = [
    "vault.slv.json",
    "vault.slv.v1-backup.json",
    "Vault.SLV.pre-rekey-20261210.json",
    "vault.slv.4f2a.tmp",
];

/// A source folder that holds the vault folder of SweepLoom next to a normal file.
fn vault_in_source(f: &Fx) {
    f.put("notes.txt", b"hello", 10);
    for (i, name) in VAULT_NAMES.iter().enumerate() {
        f.put(
            &format!("SweepLoom/{name}"),
            &with_hello(&i.to_string()),
            10,
        );
    }
}

fn touches(actions: &[Action], name: &str) -> bool {
    actions.iter().any(|a| match a {
        Action::Copy { rel, .. }
        | Action::Update { rel, .. }
        | Action::Conflict { rel, .. }
        | Action::Delete { rel } => rel.file_name().eq_ignore_ascii_case(name),
        _ => false,
    })
}

#[test]
fn a_folder_job_leaves_vault_files_out_and_says_so() {
    let f = fx(TargetFsKind::ExFat);
    vault_in_source(&f);
    let job = f.job(Mode::Copy);
    let (p, r) = f.sync(&job, &StdFs);
    assert_eq!(r.outcome, Outcome::Done);
    assert_eq!(r.totals.copy_files, 1, "only notes.txt");
    assert_eq!(f.target("notes.txt").as_deref(), Some(&b"hello"[..]));
    assert_eq!(f.names("SweepLoom"), Vec::<String>::new());
    assert!(leaks(&f).is_empty(), "no byte of a Hello slot on the stick");
    let warned: Vec<&RelPath> = p
        .warnings
        .iter()
        .filter(|w| w.text == VAULT_LEFT_OUT)
        .filter_map(|w| w.rel.as_ref())
        .collect();
    assert_eq!(warned.len(), VAULT_NAMES.len(), "one line per vault file");
    for name in VAULT_NAMES {
        assert!(!touches(&p.actions, name), "{name}");
    }
    // The next plan copies nothing again and raises no conflict.
    let again = f.plan(&job, &StdFs).unwrap();
    assert_eq!(again.totals.copy_files + again.totals.update_files, 0);
    assert_eq!(again.totals.conflicts, 0);
}

#[test]
fn vault_files_already_on_the_drive_are_stripped_in_place_and_never_touched_by_the_job() {
    let f = fx(TargetFsKind::ExFat);
    vault_in_source(&f);
    let mut job = f.job(Mode::Mirror);
    f.sync(&job, &StdFs);
    // What an older version left: raw copies in the job folder and the archive, a part file.
    f.put_target("SweepLoom/vault.slv.json", &with_hello("old"), 5);
    f.put_target("Old/vault.slv.v1-backup.json", &with_hello("older"), 5);
    let part = f
        .roots
        .target
        .join("SweepLoom")
        .join(part_name("vault.slv.json"));
    fs::write(&part, with_hello("cut")).unwrap();
    let archived = archive::root(&f.roots.meta)
        .join("2026-12-01_090000")
        .join("Work ~j-work");
    fs::create_dir_all(&archived).unwrap();
    fs::write(archived.join("vault.slv.json"), with_hello("archived")).unwrap();
    fs::write(archived.join("plain.txt"), b"not a vault").unwrap();
    // A vault-named file that is not a vault file is left alone.
    f.put_target("vault.slv.notes.json", b"[1,2,3]", 5);
    assert_eq!(leaks(&f).len(), 4);

    let folders = [f.roots.target.clone()];
    let r = strip_on(&f.roots.meta, &folders, &StdFs);
    assert_eq!((r.rewritten, r.parts_removed, r.failed.len()), (3, 1, 0));
    assert!(leaks(&f).is_empty(), "{:?}", leaks(&f));
    assert!(!part.exists());
    assert_eq!(
        f.target("vault.slv.notes.json").as_deref(),
        Some(&b"[1,2,3]"[..])
    );
    assert_eq!(
        fs::read(archived.join("vault.slv.json")).unwrap(),
        strip(&with_hello("archived")).unwrap(),
        "rewritten in place, not archived again"
    );
    assert_eq!((r.parts_hello, r.complete), (1, true));
    let again = strip_on(&f.roots.meta, &folders, &StdFs);
    assert_eq!(
        (again.rewritten, again.parts_removed, again.known),
        (0, 0, 3),
        "the marker of the complete walk spares the next arrival the reads"
    );

    // Mirror never moves the drive's vault files into the archive, and the source's are not copied.
    job.keep_versions = true;
    let p = f.plan(&job, &StdFs).unwrap();
    for name in ["vault.slv.json", "vault.slv.v1-backup.json"] {
        assert!(!touches(&p.actions, name), "{name}: {:?}", p.actions);
    }
    f.sync(&job, &StdFs);
    assert!(f.target("SweepLoom/vault.slv.json").is_some());
    assert!(leaks(&f).is_empty());
}

#[test]
fn the_part_file_of_a_vault_file_is_never_finished() {
    let f = fx(TargetFsKind::ExFat);
    f.put("a.txt", b"a", 10);
    f.put("vault.slv.json", &with_hello("src"), 10);
    let job = f.job(Mode::Copy);
    f.sync(&job, &StdFs);
    // Every condition of the plan-time recovery holds: the run stamp, the old copy in that run's
    // archive, and a part file whose size and mtime equal the source's.
    let run = manifest::load(&StdFs, &f.roots.meta, &job.id)
        .unwrap()
        .man
        .run;
    assert!(!run.is_empty());
    let rel = RelPath("vault.slv.json".into());
    let old = archive::path_for(&f.roots.meta, &run, &archive::job_key(&job), &rel).unwrap();
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, b"old").unwrap();
    let part = f.roots.target.join(part_name("vault.slv.json"));
    fs::write(&part, with_hello("src")).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&part)
        .unwrap()
        .set_modified(t(10))
        .unwrap();
    f.plan(&job, &StdFs).unwrap();
    assert!(
        f.target("vault.slv.json").is_none(),
        "never renamed into place with its Hello data"
    );
    assert!(part.exists(), "nor deleted: it may be the only copy");
    // The arrival strip, which has `prepare`, keeps it without the Hello data.
    let r = strip_on(&f.roots.meta, std::slice::from_ref(&f.roots.target), &StdFs);
    assert_eq!((r.parts_restored, r.parts_hello), (1, 1));
    assert!(!part.exists());
    assert_eq!(
        f.target("vault.slv.json"),
        Some(strip(&with_hello("src")).unwrap())
    );
    assert!(leaks(&f).is_empty());
}

#[test]
fn leftover_part_files_of_vault_copies_are_settled_and_reported() {
    let f = fx(TargetFsKind::ExFat);
    let dir = vault_dir(&f);
    fs::create_dir_all(&dir).unwrap();
    // A whole copy whose rename was cut: the only one, kept without its Hello data.
    let cut = dir.join(part_name("vault.slv.20261201-090000.json"));
    fs::write(&cut, with_hello("yanked")).unwrap();
    // One cut short while it was written: it never became a file.
    let torn = dir.join(part_name("vault.slv.20261202-090000.json"));
    fs::write(&torn, &with_hello("torn")[..40]).unwrap();
    let other = dir.join(part_name("notes.txt"));
    fs::write(&other, b"not ours").unwrap();
    let r = strip_on(&f.roots.meta, &[], &StdFs);
    assert_eq!(
        (r.parts_restored, r.parts_removed, r.parts_hello),
        (1, 1, 1)
    );
    assert_eq!((r.rewritten, r.failed.len()), (0, 0));
    assert!(!cut.exists() && !torn.exists() && other.exists());
    assert_eq!(
        fs::read(dir.join("vault.slv.20261201-090000.json")).unwrap(),
        strip(&with_hello("yanked")).unwrap()
    );
    assert!(leaks(&f).is_empty());
    let again = strip_on(&f.roots.meta, &[], &StdFs);
    assert_eq!((again.parts_removed, again.unchanged), (0, 1));
}
