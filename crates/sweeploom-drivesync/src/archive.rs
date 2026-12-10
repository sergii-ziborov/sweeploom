//! The dated archive of replaced and deleted files. Owner: B1.
//!
//! **Stub.**

use std::io;
use std::path::Path;
use std::time::SystemTime;

use crate::fs::TargetFs;

/// Remove archive folders older than `keep_days` beyond the newest `keep_runs`.
/// Returns how many folders were removed. The stub removes none.
pub fn prune_archive(
    _meta: &Path,
    _fs: &dyn TargetFs,
    _keep_days: u32,
    _keep_runs: usize,
    _now: SystemTime,
) -> io::Result<usize> {
    Ok(0)
}
