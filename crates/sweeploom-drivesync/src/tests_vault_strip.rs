//! The vault job with `prepare_vault` (strip Hello from drive copies) and the one-time rewrite of
//! copies written before. The strip here is a stand-in: it drops the header's `hello` array.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::clock::days_from_civil;
use crate::fs::StdFs;
use crate::names::is_vault_lock;
use crate::plan::plan_with;
use crate::report::{Outcome, RunHooks, RunReport, VaultCheck};
use crate::run::run_with;
use crate::tests_util::{FakeSource, Fx, fx};
use crate::types::{ConflictRule, Job, Mode, Source, TargetFsKind};

pub(crate) const PLANTED: &str = "PLANTED-HELLO-SLOT-0123456789";

pub(crate) fn with_hello(body: &str) -> Vec<u8> {
    format!(
        r#"{{"version":2,"id":"A1","salt":"s","dek_nonce":"n","dek":"d","body_nonce":"b","body":"{body}","hello":[{{"device":"pc","challenge":"{PLANTED}"}}]}}"#
    )
    .into_bytes()
}

/// What the real strip does to a header: no `hello`. Anything else is not a vault file.
pub(crate) fn strip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let map = v.as_object_mut().ok_or("not a vault file")?;
    if map.remove("hello").is_none() {
        return Ok(bytes.to_vec());
    }
    serde_json::to_vec(&v).map_err(|e| e.to_string())
}

/// The arrival strip with the stand-in over `folders`: nothing live, never stopped.
pub(crate) fn strip_on(
    meta: &Path,
    folders: &[PathBuf],
    fs: &dyn crate::TargetFs,
) -> crate::StripReport {
    let cancel = AtomicBool::new(false);
    let scope = crate::StripScope {
        folders,
        live: &[],
        cancel: &cancel,
    };
    crate::strip_vault_copies(meta, &scope, fs, &strip).unwrap()
}

fn setup(bytes: &[u8]) -> (Fx, Job) {
    let f = fx(TargetFsKind::ExFat);
    fs::write(f.src.join("vault.slv.json"), bytes).unwrap();
    let mut job = f.job(Mode::Copy);
    job.id = "j-vault".into();
    job.source = Source::Vault;
    job.target = String::new();
    job.conflict = ConflictRule::SourceWins;
    (f, job)
}

fn at(day: u32) -> SystemTime {
    let secs = days_from_civil(2026, 12, day) * 86_400 + 9 * 3600;
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(secs).unwrap())
}

/// One run with `prepare` and a verify hook that records the bytes it was given.
fn go(
    f: &Fx,
    job: &Job,
    prepare: Option<crate::PrepareVault<'_>>,
    seen: &RefCell<Vec<Vec<u8>>>,
    day: u32,
) -> RunReport {
    let cancel = AtomicBool::new(false);
    let src = FakeSource::new();
    let p = plan_with(job, &f.roots, &StdFs, &src, &cancel).unwrap();
    let verify = |b: &[u8]| {
        seen.borrow_mut().push(b.to_vec());
        Ok(VaultCheck::Verified)
    };
    let now = || at(day);
    let hooks = RunHooks {
        progress: &|_| {},
        verify_vault: Some(&verify),
        prepare_vault: prepare,
        now: &now,
    };
    run_with(&p, job, &f.roots, &StdFs, &src, &hooks, &cancel).unwrap()
}

pub(crate) fn vault_dir(f: &Fx) -> PathBuf {
    f.roots.meta.join("vault")
}

pub(crate) fn copies(f: &Fx) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = fs::read_dir(vault_dir(f))
        .map(|d| {
            d.map(|e| e.unwrap())
                .filter(|e| !is_vault_lock(&e.file_name().to_string_lossy()))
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

/// Every file under `root`, part files and folders of the engine included.
fn walk(root: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

pub(crate) fn leaks(f: &Fx) -> Vec<PathBuf> {
    let mut files = Vec::new();
    walk(&f.vol, &mut files);
    files
        .into_iter()
        .filter(|p| String::from_utf8_lossy(&fs::read(p).unwrap()).contains(PLANTED))
        .collect()
}

#[test]
fn a_vault_with_hello_is_copied_without_it_and_the_second_run_dedupes() {
    let (f, job) = setup(&with_hello("one"));
    let seen = RefCell::new(Vec::new());
    let r = go(&f, &job, Some(&strip), &seen, 10);
    assert_eq!((r.outcome, r.totals.copy_files), (Outcome::Done, 1));
    let c = copies(&f);
    assert_eq!(c.len(), 1);
    assert!(!String::from_utf8_lossy(&c[0].1).contains("hello"));
    assert_eq!(
        r.totals.copy_bytes,
        c[0].1.len() as u64,
        "the stripped size"
    );
    assert_eq!(
        *seen.borrow(),
        [c[0].1.clone()],
        "the check saw the stripped bytes"
    );
    assert!(
        leaks(&f).is_empty(),
        "no byte of the planted slot on the stick"
    );
    let r = go(&f, &job, Some(&strip), &seen, 11);
    assert_eq!((r.outcome, r.totals.copy_files), (Outcome::Done, 0));
    assert_eq!(copies(&f).len(), 1, "same stripped bytes: no new copy");
    assert_eq!(seen.borrow().len(), 1, "a deduped run is not checked again");
}

#[test]
fn without_the_hook_the_bytes_are_copied_as_they_are() {
    let original = with_hello("one");
    let (f, job) = setup(&original);
    go(&f, &job, None, &RefCell::new(Vec::new()), 10);
    assert_eq!(copies(&f)[0].1, original);
    assert_eq!(
        leaks(&f).len(),
        1,
        "the leak scan does see an unstripped copy"
    );
}

#[test]
fn the_hook_runs_before_the_hash_that_dedupes() {
    // The newest copy on the stick is the stripped file. The source still has Hello. If the SHA
    // were taken before the hook, it would not match the stripped copy and a second copy would
    // be written.
    let (f, job) = setup(&with_hello("one"));
    let seen = RefCell::new(Vec::new());
    go(&f, &job, Some(&strip), &seen, 10);
    let before = copies(&f);
    let r = go(&f, &job, Some(&strip), &seen, 11);
    assert_eq!(r.totals.copy_files, 0);
    assert_eq!(copies(&f), before);
    // And the other way: a hook that changes the bytes changes what is compared.
    let upper = |b: &[u8]| Ok(b.to_ascii_uppercase());
    let r = go(&f, &job, Some(&upper), &seen, 12);
    assert_eq!(
        r.totals.copy_files, 1,
        "different prepared bytes are a new copy"
    );
    assert_eq!(copies(&f).len(), 2);
}

#[test]
fn a_hook_that_refuses_the_file_is_a_failed_check() {
    let (f, job) = setup(&with_hello("one"));
    let refuse = |_: &[u8]| Err("not a vault file".to_owned());
    let r = go(&f, &job, Some(&refuse), &RefCell::new(Vec::new()), 10);
    assert!(matches!(r.outcome, Outcome::Failed(ref t) if t.contains("damaged")));
    assert!(copies(&f).is_empty());
}
