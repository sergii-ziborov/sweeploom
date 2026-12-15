//! The one-time rewrite of vault copies that were written before the copies were stripped of
//! their Windows Hello slots.
//!
//! Each copy that `prepare` changes is rewritten through the same yank-safe path as a new copy:
//! part file, `sync_all`, rename. The name stays, so retention and ordering do not change. A file
//! that cannot be rewritten stays as it was and is reported; the others go on. A rewrite is not a
//! secure erase: flash storage can keep the old bytes.

use std::io;
use std::path::Path;

use crate::fs::TargetFs;
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_keep;

/// What [`strip_vault_copies`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripReport {
    /// Copies rewritten: they held something `prepare` removed.
    pub rewritten: usize,
    /// Copies that were already as `prepare` makes them.
    pub unchanged: usize,
    /// Copies left as they were, with the reason: (file name, text).
    pub failed: Vec<(String, String)>,
}

/// Rewrite every copy in `<meta>\vault` that `prepare` changes. `meta` is the drive's
/// `.sweeploom-sync`. Only an unreadable folder is an error; one bad file is a `failed` entry.
pub fn strip_vault_copies(
    meta: &Path,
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
    Ok(report)
}
