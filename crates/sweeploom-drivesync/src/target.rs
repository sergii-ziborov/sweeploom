//! The target listing and the plan-time recovery of interrupted writes (B.4.4, B.4.5).

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::SyncError;
use crate::archive;
use crate::clock::{same_mtime, to_ns};
use crate::exclude::matches_exclude_ci;
use crate::fold::Keyer;
use crate::fs::{Meta, TargetFs};
use crate::manifest::{ManEntry, Manifest, Origin};
use crate::names::{case_target, is_internal, is_vault_lock, is_vault_name, part_target};
use crate::source::SourceFs;
use crate::types::{Job, Roots, Warning};
use crate::vault_strip_walk::clean_vault_header;
use crate::walk::RelPath;

/// A file on the target.
#[derive(Clone, Debug)]
pub(crate) struct TgtFile {
    pub rel: RelPath,
    pub meta: Meta,
}

/// What the target folder holds.
#[derive(Default)]
pub(crate) struct Target {
    pub files: Vec<TgtFile>,
    pub dirs: Vec<RelPath>,
    /// Leftover `.name.sweeploom-part` files: the final path they belong to, and their metadata.
    pub parts: Vec<(RelPath, Meta)>,
    /// Leftover `.name.sweeploom-case` temporaries: the name they were renamed to.
    pub case_tmps: Vec<RelPath>,
    /// Vault files: never the job's, but their names are taken.
    pub vault_files: Vec<RelPath>,
}

/// List the target folder. A missing folder is empty. Excluded paths are left out.
pub(crate) fn list(
    fs: &dyn TargetFs,
    root: &Path,
    job: &Job,
    ci_match: bool,
    cancel: &AtomicBool,
) -> Result<Target, SyncError> {
    let mut out = Target::default();
    let mut stack: Vec<Option<RelPath>> = vec![None];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(SyncError::Cancelled);
        }
        let path = match &dir {
            Some(d) => d.under(root)?,
            None => root.to_path_buf(),
        };
        let entries = match fs.read_dir(&path) {
            Ok(list) => list,
            Err(e) if dir.is_none() && e.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(SyncError::Io(e)),
        };
        for e in entries {
            if let Some(name) = part_target(&e.name).filter(|_| !e.meta.is_dir) {
                out.parts.push((RelPath::child(dir.as_ref(), name), e.meta));
                continue;
            }
            if let Some(name) = case_target(&e.name) {
                out.case_tmps.push(RelPath::child(dir.as_ref(), name));
                continue;
            }
            let rel = RelPath::child(dir.as_ref(), &e.name);
            // A vault file on the drive is not the job's: it is never listed, so it is never
            // compared, replaced or archived (the arrival strip rewrites it in place). The vault's
            // write lock is kept out the same way.
            if !e.meta.is_dir && (is_vault_name(&e.name) || is_vault_lock(&e.name)) {
                out.vault_files.push(rel);
                continue;
            }
            if is_internal(&e.name)
                || !rel.is_safe()
                || matches_exclude_ci(&job.excludes, &rel, e.meta.is_dir, ci_match)
            {
                continue;
            }
            if e.meta.is_dir {
                out.dirs.push(rel.clone());
                stack.push(Some(rel));
            } else {
                out.files.push(TgtFile { rel, meta: e.meta });
            }
        }
    }
    Ok(out)
}

/// What the recovery needs to know.
pub(crate) struct Recover<'a> {
    pub fs: &'a dyn TargetFs,
    pub src: &'a dyn SourceFs,
    pub roots: &'a Roots,
    pub source: &'a Path,
    pub job: &'a Job,
    pub keyer: Keyer,
}

/// Finish or clean up interrupted writes before diffing. Returns true when the manifest changed.
///
/// - A complete part file (size and mtime equal the source's) whose final file is missing and
///   whose old copy is in the last run's archive is renamed into place, exactly once.
/// - Any other part file is deleted.
/// - A case-rename temporary goes back to its final name when that name is free.
/// - A leftover of a vault file is settled as [`settle_vault`] says.
pub(crate) fn recover(
    r: &Recover<'_>,
    tgt: &mut Target,
    man: &mut Manifest,
    warnings: &mut Vec<Warning>,
) -> io::Result<bool> {
    let mut changed = false;
    for (rel, part_meta) in std::mem::take(&mut tgt.parts) {
        let final_ = rel.under(&r.roots.target)?;
        let part = final_.with_file_name(crate::names::part_name(rel.file_name()));
        if is_vault_name(rel.file_name()) {
            settle_vault(r, tgt, rel, &part)?;
            continue;
        }
        if finish_ok(r, &rel, &part_meta, man) && r.fs.metadata(&final_).is_err() {
            r.fs.rename(&part, &final_)?;
            let dst = r.fs.metadata(&final_)?;
            let src = r.src.stat(&rel.under(r.source)?)?;
            let entry = ManEntry {
                src: (src.size, to_ns(src.mtime)),
                dst: (dst.size, to_ns(dst.mtime)),
                sha256: None,
                origin: Origin::Sync,
            };
            man.files.insert(r.keyer.key(&rel.0), entry);
            tgt.files.push(TgtFile { rel, meta: dst });
            changed = true;
        } else {
            r.fs.remove_file(&part)?;
        }
    }
    for rel in std::mem::take(&mut tgt.case_tmps) {
        let final_ = rel.under(&r.roots.target)?;
        let tmp = final_.with_file_name(crate::names::case_name(rel.file_name()));
        if is_vault_name(rel.file_name()) {
            settle_vault(r, tgt, rel, &tmp)?;
            continue;
        }
        let key = r.keyer.key(&rel.0);
        let taken = (tgt.files.iter().map(|f| &f.rel))
            .chain(tgt.dirs.iter())
            .chain(tgt.vault_files.iter())
            .any(|k| r.keyer.key(&k.0) == key);
        if taken {
            warnings.push(Warning {
                text: "A file from an interrupted rename was left on the drive".into(),
                rel: Some(rel),
            });
            continue;
        }
        r.fs.rename(&tmp, &final_)?;
        match r.fs.metadata(&final_) {
            Ok(m) if m.is_dir => tgt.dirs.push(rel),
            Ok(meta) => tgt.files.push(TgtFile { rel, meta }),
            Err(e) => return Err(e),
        }
    }
    Ok(changed)
}

/// A part file or case-rename temporary of a vault file: deleted when its final file exists.
/// When the final file is missing it is renamed into place if it is a whole vault file without
/// Hello data (a yank during the rename of the arrival strip's rewrite left only it). Any other
/// one is left as it is: it may be the only copy of a vault file and may hold Hello data, and
/// planning has no `prepare` to take that out. The arrival strip settles it.
fn settle_vault(
    r: &Recover<'_>,
    tgt: &mut Target,
    rel: RelPath,
    leftover: &Path,
) -> io::Result<()> {
    let final_ = rel.under(&r.roots.target)?;
    match r.fs.metadata(&final_) {
        Ok(_) => r.fs.remove_file(leftover),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if r.fs.read(leftover).is_ok_and(|b| clean_vault_header(&b)) {
                r.fs.rename(leftover, &final_)?;
                tgt.vault_files.push(rel);
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// The recovery rule's conditions, except "final is missing".
fn finish_ok(r: &Recover<'_>, rel: &RelPath, part: &Meta, man: &Manifest) -> bool {
    if man.run.is_empty() {
        return false;
    }
    let Ok(src) = rel.under(r.source).and_then(|p| r.src.stat(&p)) else {
        return false;
    };
    let complete =
        !src.is_dir && src.size == part.size && same_mtime(src.mtime, part.mtime, r.roots.fs);
    let old = archive::path_for(&r.roots.meta, &man.run, &archive::job_key(r.job), rel);
    complete && old.is_ok_and(|p| r.fs.metadata(&p).is_ok())
}
