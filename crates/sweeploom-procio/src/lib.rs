//! Open files and I/O totals of other processes. Read-only and bounded.
//!
//! Windows reads one handle-table snapshot per batch and resolves each file
//! handle on a watched worker; Linux reads `/proc`; macOS uses libproc. No
//! call blocks its caller for longer than `Limits::budget` plus a short grace.

use std::path::PathBuf;
use std::time::Duration;

use sweeploom_core::ProcessKey;

/// Bounds for one batch of listings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Handles inspected per member.
    pub max_handles: usize,
    /// Items kept per member.
    pub max_items: usize,
    /// Time budget for the whole batch.
    pub budget: Duration,
    /// A background (Watch) batch: its stalls count against the background
    /// budget, never the foreground one.
    pub background: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_handles: 8192,
            max_items: 2000,
            budget: Duration::from_secs(4),
            background: false,
        }
    }
}

/// Whether an open path is a file or a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpenKind {
    /// Regular file.
    File,
    /// Directory.
    Dir,
}

/// One open path of a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenFile {
    /// Absolute path.
    pub path: PathBuf,
    /// File or directory.
    pub kind: OpenKind,
    /// Opened for reading. Always false for directories.
    pub read: bool,
    /// Opened for writing. Always false for directories.
    pub write: bool,
}

/// Why a process could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Kernel, protected or system process.
    Protected,
    /// Needs administrator rights.
    Elevated,
    /// Belongs to another user.
    OtherUser,
    /// Any other OS error code.
    Other(i32),
}

/// Result of listing one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing {
    /// Open paths, with how complete the list is.
    Files {
        /// Deduplicated open paths.
        items: Vec<OpenFile>,
        /// The `max_items` cap cut the list.
        truncated: bool,
        /// The time budget ended before the list was complete.
        timed_out: bool,
        /// Handles that could not be resolved.
        skipped: usize,
    },
    /// The process could not be opened.
    Denied(Access),
    /// This platform or build cannot list open files.
    Unsupported(&'static str),
    /// The process ended or its pid was reused.
    Gone,
}

/// Cumulative I/O counters of one process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoTotals {
    /// Bytes read from storage.
    pub read_bytes: u64,
    /// Bytes written to storage.
    pub write_bytes: u64,
    /// Windows OtherTransferCount.
    pub other_bytes: Option<u64>,
    /// Linux rchar and wchar.
    pub logical: Option<(u64, u64)>,
    /// The process history deltas for this process are real.
    pub history_ok: bool,
}

/// One handle-table snapshot for all keys. Members stream to `sink` as they finish.
///
/// Every member is checked against its start time first; a reused pid is `Gone`.
/// Batches run one at a time across the process: a second caller waits on its
/// own thread. Once too many workers of the batch's kind (foreground or
/// background) were abandoned, every member is `Unsupported`.
pub fn open_files_many(
    keys: &[ProcessKey],
    limits: &Limits,
    sink: &mut dyn FnMut(ProcessKey, Listing),
) {
    let _batch = budget::serialize();
    if let Some(why) = budget::blocked(limits.background) {
        keys.iter()
            .for_each(|key| sink(*key, Listing::Unsupported(why)));
        return;
    }
    #[cfg(windows)]
    win_files::open_files_many(keys, limits, sink);
    #[cfg(target_os = "linux")]
    linux::open_files_many(keys, limits, sink);
    #[cfg(target_os = "macos")]
    macos::open_files_many(keys, limits, sink);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = limits;
        for key in keys {
            sink(
                *key,
                Listing::Unsupported("Open files are not available on this system."),
            );
        }
    }
}

/// True once foreground (Inspector) listings are paused for the session.
#[must_use]
pub fn paused() -> bool {
    budget::paused()
}

/// True once a stalled background (Watch) batch stopped background listings
/// for the session. Foreground listings are unaffected.
#[must_use]
pub fn background_stopped() -> bool {
    budget::background_stopped()
}

/// Cumulative I/O totals for each key.
///
/// A process that is gone, or whose pid was reused, reports `Access::Other`
/// with the OS "no such process" code (Windows 87, Unix `ESRCH`).
#[must_use]
pub fn io_totals_many(keys: &[ProcessKey]) -> Vec<(ProcessKey, Result<IoTotals, Access>)> {
    #[cfg(windows)]
    let out = win_io::io_totals_many(keys);
    #[cfg(target_os = "linux")]
    let out = linux::io_totals_many(keys);
    #[cfg(target_os = "macos")]
    let out = macos::io_totals_many(keys);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let out = keys
        .iter()
        .map(|key| (*key, Err(Access::Other(0))))
        .collect();
    out
}

// Each backend uses its own part of these pure helpers.
mod budget;
#[allow(dead_code)]
mod paths;
mod sign;
mod watch;

pub use sign::{Signature, signature};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win_access;
#[cfg(windows)]
mod win_files;
#[cfg(windows)]
mod win_handles;
#[cfg(windows)]
mod win_io;
#[cfg(windows)]
mod win_query;

#[cfg(test)]
mod tests;
