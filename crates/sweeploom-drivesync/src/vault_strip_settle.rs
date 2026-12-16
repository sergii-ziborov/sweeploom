//! Leftovers of interrupted vault writes (part files, case-rename temporaries) settled without
//! losing a copy. The caller holds the folder's vault lock.

use std::io;
use std::path::Path;

use crate::fs::TargetFs;
use crate::names::{case_target, part_target};
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_strip::StripReport;
use crate::vault_strip_walk::{is_vault_file_name, shown};

/// The final name of a leftover part file or case-rename temporary of a vault file.
pub(crate) fn leftover_target(name: &str) -> Option<&str> {
    part_target(name)
        .or_else(|| case_target(name))
        .filter(|target| is_vault_file_name(target))
}

/// True when `bytes` held Windows Hello data. A file `prepare` refuses (a write cut short) counts
/// when it still names the `hello` field; one that could not be read counts too.
fn held_hello(bytes: Option<&[u8]>, prepare: PrepareVault<'_>) -> bool {
    let Some(bytes) = bytes else {
        return true;
    };
    match prepare(bytes) {
        Ok(prepared) => prepared != bytes,
        Err(_) => bytes.windows(7).any(|w| w == b"\"hello\""),
    }
}

/// Settle every leftover of a vault write in `dir`. The caller holds `dir`'s vault lock.
pub(crate) fn settle_leftovers(
    fs: &dyn TargetFs,
    dir: &Path,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) {
    for entry in fs.read_dir(dir).unwrap_or_default() {
        if !entry.meta.is_dir {
            settle(fs, dir, &entry.name, prepare, report);
        }
    }
}

/// A leftover whose final file exists is deleted. One whose final file is missing may be the
/// only copy: when it is a whole vault file it is renamed into place and, if it held Hello
/// data, rewritten there without it. Any other one never became a file and is deleted.
pub(crate) fn settle(
    fs: &dyn TargetFs,
    dir: &Path,
    name: &str,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) {
    let Some(target) = leftover_target(name) else {
        return;
    };
    let path = dir.join(name);
    let bytes = fs.read(&path).ok();
    match fs.metadata(&dir.join(target)) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // It may be the only copy: one that cannot be read is left for the next arrival.
            let Some(b) = bytes.as_deref() else {
                let text = "the leftover could not be read".to_owned();
                return report.failed.push((shown(dir, name), text));
            };
            if let Ok(prepared) = prepare(b) {
                return restore(fs, dir, name, target, prepared != b, &prepared, report);
            }
        }
        Err(e) => return report.failed.push((shown(dir, name), e.to_string())),
    }
    match fs.remove_file(&path) {
        Ok(()) => {
            report.parts_removed += 1;
            if held_hello(bytes.as_deref(), prepare) {
                report.parts_hello += 1;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => report.failed.push((shown(dir, name), e.to_string())),
    }
}

/// Rename the only copy into place first (one atomic step, nothing lost), then rewrite it there
/// through the part file path when it held Hello data. A cut rewrite leaves the final file and a
/// part file: the next arrival deletes the part file and rewrites the final file.
fn restore(
    fs: &dyn TargetFs,
    dir: &Path,
    name: &str,
    target: &str,
    hello: bool,
    prepared: &[u8],
    report: &mut StripReport,
) {
    if let Err(e) = fs.rename(&dir.join(name), &dir.join(target)) {
        return report.failed.push((shown(dir, name), e.to_string()));
    }
    report.parts_restored += 1;
    if hello {
        report.parts_hello += 1;
        if let Err(e) = write(fs, dir, target, prepared) {
            report.failed.push((shown(dir, target), e.to_string()));
        }
    }
}
