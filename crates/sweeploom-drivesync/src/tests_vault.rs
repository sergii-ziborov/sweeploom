//! I.1 B 11: the vault job.

use std::cell::RefCell;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::clock::days_from_civil;
use crate::fs::StdFs;
use crate::plan::plan_with;
use crate::report::{Outcome, RunHooks, RunReport, VaultCheck};
use crate::run::run_with;
use crate::source::SourceFs;
use crate::tests_util::{FakeSource, FlakyFs, Fx, fx};
use crate::types::{ConflictRule, Job, Mode, Source, TargetFsKind};
use crate::vault_keep::{self, State};
use crate::{SyncError, UnverifiedCheck, confirm_unverified};

fn vault(id: &str, body: &str) -> Vec<u8> {
    format!(r#"{{"version":2,"id":"{id}","salt":"s","dek_nonce":"n","dek":"d","body_nonce":"b","body":"{body}"}}"#)
        .into_bytes()
}

fn setup(bytes: &[u8]) -> (Fx, Job) {
    let f = fx(TargetFsKind::ExFat);
    fs::write(f.src.join("vault.slv.json"), bytes).unwrap();
    let mut job = f.job(Mode::Copy);
    job.id = "j-vault".into();
    job.name = "Vault".into();
    job.source = Source::Vault;
    job.target = String::new();
    job.conflict = ConflictRule::SourceWins;
    (f, job)
}

fn at(day: u32) -> SystemTime {
    let secs = days_from_civil(2026, 12, day) * 86_400 + 9 * 3600;
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(secs).unwrap())
}

fn go(f: &Fx, job: &Job, src: &dyn SourceFs, check: Option<VaultCheck>, day: u32) -> RunReport {
    go_fs(f, job, src, check, day, &StdFs)
}

fn go_fs(
    f: &Fx,
    job: &Job,
    src: &dyn SourceFs,
    check: Option<VaultCheck>,
    day: u32,
    fs: &dyn crate::fs::TargetFs,
) -> RunReport {
    let cancel = AtomicBool::new(false);
    let p = plan_with(job, &f.roots, fs, src, &cancel).unwrap();
    let verify = |_: &[u8]| check.ok_or_else(|| "bad".to_owned());
    let now = || at(day);
    let hooks = RunHooks {
        progress: &|_| {},
        verify_vault: Some(&verify),
        prepare_vault: None,
        now: &now,
    };
    run_with(&p, job, &f.roots, fs, src, &hooks, &cancel).unwrap()
}

fn copies(f: &Fx) -> Vec<(String, Vec<u8>)> {
    let dir = f.roots.meta.join("vault");
    let mut out: Vec<_> = fs::read_dir(&dir)
        .map(|d| {
            d.map(|e| e.unwrap())
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().into_owned(),
                        fs::read(e.path()).unwrap(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn the_vault_is_read_once_and_exactly_those_bytes_are_written() {
    let original = vault("A1", "one");
    let (f, job) = setup(&original);
    let mut src = FakeSource::new();
    src.later = Some(vault("A1", "tampered"));
    let seen = RefCell::new(Vec::new());
    let cancel = AtomicBool::new(false);
    let p = plan_with(&job, &f.roots, &StdFs, &src, &cancel).unwrap();
    let verify = |b: &[u8]| {
        seen.borrow_mut().extend_from_slice(b);
        Ok(VaultCheck::Verified)
    };
    let now = || at(10);
    let hooks = RunHooks {
        progress: &|_| {},
        verify_vault: Some(&verify),
        prepare_vault: None,
        now: &now,
    };
    let r = run_with(&p, &job, &f.roots, &StdFs, &src, &hooks, &cancel).unwrap();
    assert_eq!(r.outcome, Outcome::Done);
    assert_eq!(src.reads.load(Ordering::SeqCst), 1);
    assert_eq!(*seen.borrow(), original);
    let c = copies(&f);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].0, "vault.slv.20261210-090000.json");
    assert_eq!(c[0].1, original);
}

#[test]
fn an_unchanged_vault_is_not_copied_again() {
    let (f, job) = setup(&vault("A1", "one"));
    let src = FakeSource::new();
    go(&f, &job, &src, Some(VaultCheck::Verified), 10);
    let r = go(&f, &job, &src, Some(VaultCheck::Verified), 11);
    assert_eq!((r.outcome, r.totals.copy_files), (Outcome::Done, 0));
    assert_eq!(copies(&f).len(), 1);
}

#[test]
fn a_locked_vault_gets_an_unverified_copy_and_a_damaged_one_none() {
    let (f, job) = setup(&vault("A1", "one"));
    let src = FakeSource::new();
    let r = go(&f, &job, &src, None, 10);
    assert!(matches!(r.outcome, Outcome::Failed(ref t) if t.contains("damaged")));
    assert!(copies(&f).is_empty(), "a damaged vault is never copied");
    go(&f, &job, &src, Some(VaultCheck::StructureOnly), 10);
    assert_eq!(copies(&f)[0].0, "vault.slv.20261210-090000.unverified.json");
    let check = |_: &[u8]| Ok(VaultCheck::Verified);
    let done = confirm_unverified(&f.roots.meta, &StdFs, &check).unwrap();
    assert!(
        matches!(done, UnverifiedCheck::Verified(ref p) if p.ends_with("vault.slv.20261210-090000.json"))
    );
    assert_eq!(
        confirm_unverified(&f.roots.meta, &StdFs, &check).unwrap(),
        UnverifiedCheck::NoneFound
    );
    fs::write(f.src.join("vault.slv.json"), vault("A1", "two")).unwrap();
    go(&f, &job, &src, Some(VaultCheck::StructureOnly), 11);
    let bad = |_: &[u8]| Err("no".to_owned());
    assert!(matches!(
        confirm_unverified(&f.roots.meta, &StdFs, &bad).unwrap(),
        UnverifiedCheck::Damaged(_)
    ));
    assert!(copies(&f).iter().any(|(n, _)| n.ends_with(".damaged.json")));
}

#[test]
fn without_a_checker_the_structure_is_checked() {
    let (f, job) = setup(&vault("A1", "one"));
    let src = FakeSource::new();
    let cancel = AtomicBool::new(false);
    let p = plan_with(&job, &f.roots, &StdFs, &src, &cancel).unwrap();
    let now = || at(10);
    let hooks = RunHooks {
        progress: &|_| {},
        verify_vault: None,
        prepare_vault: None,
        now: &now,
    };
    let r = run_with(&p, &job, &f.roots, &StdFs, &src, &hooks, &cancel).unwrap();
    assert_eq!(r.outcome, Outcome::Done);
    assert!(copies(&f)[0].0.ends_with(".unverified.json"));
    fs::write(f.src.join("vault.slv.json"), b"{\"truncated\":").unwrap();
    let r = run_with(&p, &job, &f.roots, &StdFs, &src, &hooks, &cancel).unwrap();
    assert!(matches!(r.outcome, Outcome::Failed(_)));
}

#[test]
fn retention_and_a_different_vault_keep_every_id() {
    let (f, job) = setup(&vault("A1", "v0"));
    let src = FakeSource::new();
    for day in 1..=9 {
        fs::write(
            f.src.join("vault.slv.json"),
            vault("A1", &format!("v{day}")),
        )
        .unwrap();
        go(&f, &job, &src, Some(VaultCheck::Verified), day);
    }
    let days: Vec<String> = copies(&f)
        .into_iter()
        .map(|(n, _)| n[16..18].to_owned())
        .collect();
    assert_eq!(
        days,
        ["05", "06", "07", "08", "09"],
        "5 recent; they also cover both weeks"
    );
    fs::write(f.src.join("vault.slv.json"), vault("B2", "other")).unwrap();
    let p = plan_with(&job, &f.roots, &StdFs, &src, &AtomicBool::new(false)).unwrap();
    assert!(
        p.warnings
            .iter()
            .any(|w| w.text.contains("different vault"))
    );
    let flaky = FlakyFs::default();
    go_fs(&f, &job, &src, Some(VaultCheck::Verified), 20, &flaky);
    for path in flaky.changed.lock().unwrap().iter() {
        assert!(path.starts_with(f.roots.meta.join("vault")), "{path:?}");
    }
    let ids: Vec<Option<String>> = copies(&f)
        .iter()
        .map(|(_, b)| vault_keep::header_id(b))
        .collect();
    assert!(ids.contains(&Some("A1".into())) && ids.contains(&Some("B2".into())));
    let kept = vault_keep::list(&StdFs, &f.roots.meta.join("vault")).unwrap();
    assert!(kept.iter().all(|b| b.state == State::Verified));
    assert!(kept.len() < 10, "older copies were rotated: {}", kept.len());
}

#[test]
fn the_vault_job_is_never_mirrored_and_needs_its_file() {
    let (f, mut job) = setup(&vault("A1", "one"));
    let src = FakeSource::new();
    job.mode = Mode::Mirror;
    let cancel = AtomicBool::new(false);
    assert!(matches!(
        plan_with(&job, &f.roots, &StdFs, &src, &cancel),
        Err(SyncError::InvalidConfig(_))
    ));
    job.mode = Mode::Copy;
    fs::remove_file(f.src.join("vault.slv.json")).unwrap();
    assert!(matches!(
        plan_with(&job, &f.roots, &StdFs, &src, &cancel),
        Err(SyncError::SourceMissing)
    ));
}
