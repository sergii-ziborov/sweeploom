//! Open files and I/O totals of other processes. Read-only and bounded.
//!
//! This is the contract skeleton: the platform backends land later. Until
//! then every listing is `Unsupported` and every I/O probe is denied.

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
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_handles: 8192,
            max_items: 2000,
            budget: Duration::from_secs(4),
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
pub fn open_files_many(
    keys: &[ProcessKey],
    _limits: &Limits,
    sink: &mut dyn FnMut(ProcessKey, Listing),
) {
    for key in keys {
        sink(*key, Listing::Unsupported("not implemented yet"));
    }
}

/// Cumulative I/O totals for each key.
#[must_use]
pub fn io_totals_many(keys: &[ProcessKey]) -> Vec<(ProcessKey, Result<IoTotals, Access>)> {
    keys.iter()
        .map(|key| (*key, Err(Access::Other(0))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_lists_unsupported_and_denies_io() {
        let key = ProcessKey {
            pid: 1,
            started_at_unix_ms: 2,
        };
        let mut seen = Vec::new();
        open_files_many(&[key], &Limits::default(), &mut |k, listing| {
            seen.push((k, listing));
        });
        assert_eq!(
            seen,
            vec![(key, Listing::Unsupported("not implemented yet"))]
        );
        assert_eq!(io_totals_many(&[key])[0].1, Err(Access::Other(0)));
    }
}
