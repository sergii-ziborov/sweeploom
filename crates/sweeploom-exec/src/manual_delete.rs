//! Explicit permanent deletion with immutable path identities and partial results.
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use sweeploom_core::FileIdentity;
use sweeploom_platform::file_identity;

#[path = "delete_walk.rs"]
mod walk;

/// Maximum filesystem workers used by Fast mode.
pub(crate) const FAST_WORKERS: usize = 4;

/// Immutable identity captured before the confirmation.
#[derive(Clone, Debug)]
pub struct DeleteTarget {
    /// Canonical path approved by the user.
    pub path: PathBuf,
    identity: FileIdentity,
    modified: Option<SystemTime>,
}

/// How a folder tree is traversed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeleteMode {
    /// One post-order filesystem walk.
    #[default]
    Standard,
    /// At most four workers, deepest entries first.
    Fast,
}

/// One progress update from the worker.
#[derive(Clone, Debug)]
pub struct DeleteProgress {
    /// Entries removed so far.
    pub deleted: u64,
    /// Most recently removed entry.
    pub current: Option<PathBuf>,
}

/// One path that could not be removed.
#[derive(Clone, Debug)]
pub struct DeleteFailure {
    /// Exact failed path, not merely its selected root.
    pub path: PathBuf,
    /// OS or validation error.
    pub message: String,
    /// Windows reported a real sharing/lock error.
    pub locked: bool,
}

/// Truthful outcome, including a partially deleted tree.
#[derive(Debug, Default)]
pub struct DeleteResult {
    /// Selected roots completely removed.
    pub removed: Vec<PathBuf>,
    /// Every remaining failure.
    pub failures: Vec<DeleteFailure>,
    /// Files, links and directories actually removed.
    pub deleted_entries: u64,
    /// Cancellation stopped new work.
    pub cancelled: bool,
}

/// Capture a manually selected path for permanent deletion.
pub fn prepare_delete(path: &Path, home: &Path) -> Result<DeleteTarget, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if meta.file_type().is_symlink() || reparse(&meta) {
        return Err("Links and junctions cannot be deletion roots.".into());
    }
    if let Some(reason) = super::manual_trash::path_reason(path, home, "permanently deleted") {
        return Err(reason);
    }
    let canonical = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
    let identity = file_identity(&canonical).ok_or("File identity unavailable")?;
    Ok(DeleteTarget {
        path: canonical,
        identity,
        modified: meta.modified().ok(),
    })
}

/// Delete after full path, identity and modification-time revalidation.
pub fn delete_permanent(
    targets: &[DeleteTarget],
    home: &Path,
    mode: DeleteMode,
    cancel: &AtomicBool,
    progress: impl FnMut(DeleteProgress) + Send,
) -> DeleteResult {
    run(targets, home, mode, cancel, progress, false)
}

/// Retry a partial attempt: identity is fixed, directory mtime may have changed.
pub fn retry_permanent(
    targets: &[DeleteTarget],
    home: &Path,
    mode: DeleteMode,
    cancel: &AtomicBool,
    progress: impl FnMut(DeleteProgress) + Send,
) -> DeleteResult {
    run(targets, home, mode, cancel, progress, true)
}

fn run(
    targets: &[DeleteTarget],
    home: &Path,
    mode: DeleteMode,
    cancel: &AtomicBool,
    mut progress: impl FnMut(DeleteProgress) + Send,
    retry: bool,
) -> DeleteResult {
    let mut result = DeleteResult::default();
    for target in outermost(targets) {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            result.cancelled = true;
            break;
        }
        if let Err(error) = revalidate(target, home, retry) {
            result.failures.push(DeleteFailure {
                path: target.path.clone(),
                message: error,
                locked: false,
            });
            continue;
        }
        let before = result.failures.len();
        match mode {
            DeleteMode::Standard => {
                walk::standard(&target.path, cancel, &mut result, &mut progress)
            }
            DeleteMode::Fast => walk::fast(&target.path, cancel, &mut result, &mut progress),
        }
        if result.failures.len() == before && !result.cancelled && !target.path.exists() {
            result.removed.push(target.path.clone());
        }
    }
    result
}

fn revalidate(target: &DeleteTarget, home: &Path, retry: bool) -> Result<(), String> {
    let live = prepare_delete(&target.path, home)?;
    if live.identity != target.identity {
        return Err("Changed since confirmation; select again.".into());
    }
    let directory_retry = retry && live.identity.is_dir;
    if live.modified != target.modified && !directory_retry {
        return Err("Modified since confirmation; select again.".into());
    }
    Ok(())
}

fn outermost(targets: &[DeleteTarget]) -> Vec<&DeleteTarget> {
    let mut sorted: Vec<_> = targets.iter().collect();
    sorted.sort_by_key(|target| target.path.components().count());
    let mut kept: Vec<&DeleteTarget> = Vec::new();
    for target in sorted {
        if !kept.iter().any(|root| target.path.starts_with(&root.path)) {
            kept.push(target);
        }
    }
    kept
}

pub(crate) fn is_lock_error(error: &std::io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

#[cfg(windows)]
pub(crate) fn reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
pub(crate) const fn reparse(_meta: &std::fs::Metadata) -> bool {
    false
}
