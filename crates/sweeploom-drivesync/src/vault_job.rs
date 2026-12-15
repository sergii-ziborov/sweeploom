//! The vault job (B.4.9): read once, skip duplicates, check, copy with a timestamped name, rotate.
//!
//! `Roots::source` is the vault file (`vault.slv.json`) or the vault folder holding it. Copies go
//! to `<meta>\vault`. The only deletes are the rotation's, never the last copy of a header id.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::SyncError;
use crate::clock::to_secs;
use crate::fs::TargetFs;
use crate::hash;
use crate::names::part_name;
use crate::report::{Outcome, RunHooks, RunReport, VaultCheck, VerifyVault};
use crate::review::{check_space, totals};
use crate::source::SourceFs;
use crate::types::{Action, Job, Plan, Roots, Totals, Warning};
use crate::vault_keep::{self, State, header_id};
use crate::walk::RelPath;

const VAULT_FILE: &str = "vault.slv.json";
/// The report sentence for a vault file that failed its check.
pub(crate) const DAMAGED: &str = "The vault file looks damaged; the last good backups were kept";
const OTHER_VAULT: &str = "This is a different vault than the last backup";

fn vault_file(source: &Path) -> PathBuf {
    if source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        source.to_path_buf()
    } else {
        source.join(VAULT_FILE)
    }
}

fn read_source(src: &dyn SourceFs, file: &Path) -> Result<Vec<u8>, SyncError> {
    src.read_all(file).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => SyncError::SourceMissing,
        _ => SyncError::Io(e),
    })
}

/// One `Copy` action for the vault file, with a warning when its header id differs from the
/// newest copy's.
pub(crate) fn plan(
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    src: &dyn SourceFs,
) -> Result<Plan, SyncError> {
    let file = vault_file(&roots.source);
    let meta = match src.stat(&file) {
        Ok(m) if !m.is_dir => m,
        _ => return Err(SyncError::SourceMissing),
    };
    let dir = roots.meta.join("vault");
    let mut warnings = Vec::new();
    if let Some(newest) = vault_keep::list(fs, &dir)?.first() {
        let ours = header_id(&read_source(src, &file)?);
        let theirs = fs
            .read(&dir.join(&newest.name))
            .ok()
            .and_then(|b| header_id(&b));
        if ours.is_some() && theirs.is_some() && ours != theirs {
            warnings.push(Warning {
                text: OTHER_VAULT.into(),
                rel: None,
            });
        }
    }
    let actions = vec![Action::Copy {
        rel: RelPath(VAULT_FILE.into()),
        size: meta.size,
        mtime: meta.mtime,
    }];
    check_space(fs, &roots.meta, meta.size)?;
    Ok(Plan {
        job: job.id.clone(),
        totals: totals(&actions),
        actions,
        warnings,
        review: None,
    })
}

/// Copy the vault file once, after its check.
pub(crate) fn run(
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    src: &dyn SourceFs,
    hooks: &RunHooks<'_>,
) -> Result<RunReport, SyncError> {
    let started = (hooks.now)();
    let report = |outcome: Outcome, totals: Totals, archived: usize| RunReport {
        job: job.id.clone(),
        started,
        finished: (hooks.now)(),
        outcome,
        totals,
        archived,
        errors: Vec::new(),
        archive_dir: None,
    };
    let bytes = read_source(src, &vault_file(&roots.source))?;
    // Before the hash: the dedupe, the check and the write all see the prepared bytes.
    let bytes = match hooks.prepare_vault {
        Some(prepare) => match prepare(&bytes) {
            Ok(prepared) => prepared,
            Err(_) => {
                return Ok(report(
                    Outcome::Failed(DAMAGED.into()),
                    Totals::default(),
                    0,
                ));
            }
        },
        None => bytes,
    };
    let dir = roots.meta.join("vault");
    let backups = vault_keep::list(fs, &dir)?;
    let sha = hash::of_bytes(&bytes);
    if let Some(newest) = backups.first()
        && fs
            .read(&dir.join(&newest.name))
            .is_ok_and(|b| hash::of_bytes(&b) == sha)
    {
        return Ok(report(Outcome::Done, Totals::default(), 0));
    }
    let check = match hooks.verify_vault {
        Some(verify) => verify(&bytes),
        None => structure(&bytes),
    };
    let state = match check {
        Ok(VaultCheck::Verified) => State::Verified,
        Ok(VaultCheck::StructureOnly) => State::Unverified,
        Err(_) => {
            return Ok(report(
                Outcome::Failed(DAMAGED.into()),
                Totals::default(),
                0,
            ));
        }
    };
    let mut secs = to_secs(started);
    while backups.iter().any(|b| b.secs == secs) {
        secs += 1;
    }
    let name = vault_keep::name_for(secs, state);
    if let Err(e) = write(fs, &dir, &name, &bytes) {
        return Ok(report(io_outcome(fs, roots, &e), Totals::default(), 0));
    }
    // A failed rotation leaves extra copies; it never loses one.
    let _ = rotate(fs, &dir, to_secs((hooks.now)()));
    let totals = Totals {
        copy_files: 1,
        copy_bytes: bytes.len() as u64,
        ..Totals::default()
    };
    Ok(report(Outcome::Done, totals, 0))
}

/// Part file, `sync_all`, rename: the same yank-safe write as folder jobs.
pub(crate) fn write(fs: &dyn TargetFs, dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs.create_dir_all(dir)?;
    let part = dir.join(part_name(name));
    let mut w = fs.create_part(&part)?;
    let wrote = w.write_all(bytes).and_then(|()| w.sync_all());
    drop(w);
    if let Err(e) = wrote.and_then(|()| fs.rename(&part, &dir.join(name))) {
        let _ = fs.remove_file(&part);
        return Err(e);
    }
    Ok(())
}

fn io_outcome(fs: &dyn TargetFs, roots: &Roots, e: &io::Error) -> Outcome {
    if e.kind() == io::ErrorKind::StorageFull {
        let free = fs.free_space(&roots.meta).unwrap_or(0);
        return Outcome::NoSpace { needed: 0, free };
    }
    if fs.metadata(&roots.meta).is_err() {
        return Outcome::DriveRemoved;
    }
    Outcome::Failed(e.to_string())
}

/// Delete the copies retention does not keep. Returns how many went.
fn rotate(fs: &dyn TargetFs, dir: &Path, now_secs: i64) -> io::Result<usize> {
    let with_ids: Vec<_> = vault_keep::list(fs, dir)?
        .into_iter()
        .map(|b| {
            let id = fs
                .read(&dir.join(&b.name))
                .ok()
                .and_then(|bytes| header_id(&bytes));
            (b, id)
        })
        .collect();
    let gone = vault_keep::to_delete(&with_ids, now_secs);
    for name in &gone {
        fs.remove_file(&dir.join(name))?;
    }
    Ok(gone.len())
}

/// Without a checker: the header parses and has the fields every vault file has.
fn structure(bytes: &[u8]) -> Result<VaultCheck, String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| DAMAGED.to_owned())?;
    let ok = ["salt", "dek_nonce", "dek", "body_nonce", "body"]
        .iter()
        .all(|k| v.get(k).is_some_and(serde_json::Value::is_string));
    if ok {
        Ok(VaultCheck::StructureOnly)
    } else {
        Err(DAMAGED.into())
    }
}

/// How [`confirm_unverified`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnverifiedCheck {
    /// No unverified copy on the drive.
    NoneFound,
    /// The newest unverified copy opened; it was renamed to this verified name.
    Verified(PathBuf),
    /// Still only structure-checked (the vault is locked again).
    StillUnverified,
    /// It failed the check; it was renamed to this `.damaged` name and is kept.
    Damaged(PathBuf),
}

/// After an unlock while the drive is present: check the newest unverified vault copy and drop
/// `.unverified` from its name, or flag it damaged (B.4.9 #3). `meta` is the drive's
/// `.sweeploom-sync`.
pub fn confirm_unverified(
    meta: &Path,
    fs: &dyn TargetFs,
    verify: VerifyVault<'_>,
) -> io::Result<UnverifiedCheck> {
    let dir = meta.join("vault");
    let list = vault_keep::list(fs, &dir)?;
    let Some(b) = list.iter().find(|b| b.state == State::Unverified) else {
        return Ok(UnverifiedCheck::NoneFound);
    };
    let from = dir.join(&b.name);
    let state = match verify(&fs.read(&from)?) {
        Ok(VaultCheck::Verified) => State::Verified,
        Ok(VaultCheck::StructureOnly) => return Ok(UnverifiedCheck::StillUnverified),
        Err(_) => State::Damaged,
    };
    let to = dir.join(vault_keep::name_for(b.secs, state));
    if fs.metadata(&to).is_ok() {
        return Ok(UnverifiedCheck::StillUnverified);
    }
    fs.rename(&from, &to)?;
    Ok(if state == State::Verified {
        UnverifiedCheck::Verified(to)
    } else {
        UnverifiedCheck::Damaged(to)
    })
}
