//! The rewrite of vault files on a drive that still hold Windows Hello slots: copies written
//! before the Vault job stripped them, and vault files an older folder job copied byte for byte.
//!
//! Each file that `prepare` changes is rewritten through the same yank-safe path as a new copy:
//! part file, `sync_all`, rename. The name stays, so retention and ordering do not change. A file
//! that cannot be rewritten stays as it was and is reported; the others go on. A rewrite is not a
//! secure erase: flash storage can keep the old bytes.
//!
//! Where it looks: the Vault job's `<meta>\vault`, the archive tree, and the folders the caller
//! names (the folder jobs' targets). Leftover part files of vault files are deleted: a yank cut
//! their write short, so they never became a file, but they can hold the raw bytes.

use std::io;
use std::path::{Path, PathBuf};

use crate::archive;
use crate::fs::TargetFs;
use crate::names::{is_internal, is_vault_name, part_target};
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_keep;

/// What [`strip_vault_copies`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripReport {
    /// Files rewritten: they held something `prepare` removed.
    pub rewritten: usize,
    /// Files that were already as `prepare` makes them.
    pub unchanged: usize,
    /// Leftover part files of vault files that were deleted.
    pub parts_removed: usize,
    /// Files left as they were, with the reason: (file name or path, text).
    pub failed: Vec<(String, String)>,
}

/// Rewrite every vault file on the drive that `prepare` changes. `meta` is the drive's
/// `.sweeploom-sync`; `folders` are the folder jobs' targets. Only an unreadable `<meta>\vault`
/// is an error; one bad file is a `failed` entry, and a folder that cannot be listed is skipped
/// (the next arrival tries again).
pub fn strip_vault_copies(
    meta: &Path,
    folders: &[PathBuf],
    fs: &dyn TargetFs,
    prepare: PrepareVault<'_>,
) -> io::Result<StripReport> {
    let dir = meta.join("vault");
    let mut report = StripReport::default();
    for copy in vault_keep::list(fs, &dir)? {
        let path = dir.join(&copy.name);
        let one = fs
            .read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Ok((prepare(&bytes)?, bytes)));
        match one {
            Ok((prepared, bytes)) if prepared == bytes => report.unchanged += 1,
            Ok((prepared, _)) => match write(fs, &dir, &copy.name, &prepared) {
                Ok(()) => report.rewritten += 1,
                Err(e) => report.failed.push((copy.name, e.to_string())),
            },
            Err(text) => report.failed.push((copy.name, text)),
        }
    }
    for entry in fs.read_dir(&dir).unwrap_or_default() {
        if !entry.meta.is_dir {
            remove_part(fs, &dir, &entry.name, &mut report);
        }
    }
    let mut trees = vec![archive::root(meta)];
    trees.extend(folders.iter().cloned());
    for root in trees {
        strip_tree(fs, &root, prepare, &mut report);
    }
    Ok(report)
}

/// Delete `name` in `dir` when it is the part file of a vault file.
fn remove_part(fs: &dyn TargetFs, dir: &Path, name: &str, report: &mut StripReport) {
    if !part_target(name).is_some_and(is_vault_name) {
        return;
    }
    match fs.remove_file(&dir.join(name)) {
        Ok(()) => report.parts_removed += 1,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => report.failed.push((shown(dir, name), e.to_string())),
    }
}

/// Every vault file under `root` that parses as a vault header and holds what `prepare` removes
/// is rewritten in place. A vault-named file that is not a vault file is left alone.
fn strip_tree(fs: &dyn TargetFs, root: &Path, prepare: PrepareVault<'_>, report: &mut StripReport) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs.read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            if entry.meta.is_dir {
                if !is_internal(&entry.name) {
                    stack.push(dir.join(&entry.name));
                }
                continue;
            }
            remove_part(fs, &dir, &entry.name, report);
            if is_vault_name(&entry.name) {
                rewrite(fs, &dir, &entry.name, prepare, report);
            }
        }
    }
}

fn rewrite(
    fs: &dyn TargetFs,
    dir: &Path,
    name: &str,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) {
    let bytes = match fs.read(&dir.join(name)) {
        Ok(bytes) => bytes,
        Err(e) => return report.failed.push((shown(dir, name), e.to_string())),
    };
    let Ok(prepared) = prepare(&bytes) else {
        return;
    };
    if prepared == bytes {
        report.unchanged += 1;
        return;
    }
    match write(fs, dir, name, &prepared) {
        Ok(()) => report.rewritten += 1,
        Err(e) => report.failed.push((shown(dir, name), e.to_string())),
    }
}

fn shown(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}
