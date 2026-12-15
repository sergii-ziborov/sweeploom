//! Run hooks, progress and reports. Frozen contract (Vault P0).

use std::path::PathBuf;
use std::time::SystemTime;

use crate::types::{ReviewReason, Totals};
use crate::walk::RelPath;

/// Checks the vault file before a vault job copies it.
pub type VerifyVault<'a> = &'a dyn Fn(&[u8]) -> Result<VaultCheck, String>;

/// Changes the vault file's bytes before they are hashed, checked and written (strips the
/// Windows Hello slots). The error text only says the file is not a vault file.
pub type PrepareVault<'a> = &'a dyn Fn(&[u8]) -> Result<Vec<u8>, String>;

/// Callbacks for a run.
pub struct RunHooks<'a> {
    /// Progress, throttled by the caller to four a second.
    pub progress: &'a dyn Fn(Progress),
    /// Vault job: check the file before it is copied.
    pub verify_vault: Option<VerifyVault<'a>>,
    /// Vault job: transform the bytes right after they are read, before the hash that dedupes
    /// against the newest copy, the check and the write. `None` copies the bytes as they are.
    pub prepare_vault: Option<PrepareVault<'a>>,
    /// The clock.
    pub now: &'a dyn Fn() -> SystemTime,
}

/// How far a vault check could go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultCheck {
    /// Opened with the key.
    Verified,
    /// Only the structure was checked (the vault is locked).
    StructureOnly,
}

/// Where a run is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Files done.
    pub files_done: usize,
    /// Files in all.
    pub files_total: usize,
    /// Bytes done.
    pub bytes_done: u64,
    /// Bytes in all.
    pub bytes_total: u64,
    /// The file being copied.
    pub current: Option<RelPath>,
}

/// What a run did.
#[derive(Clone, Debug, PartialEq)]
pub struct RunReport {
    /// Job id.
    pub job: String,
    /// Start time.
    pub started: SystemTime,
    /// End time.
    pub finished: SystemTime,
    /// How it ended.
    pub outcome: Outcome,
    /// What was done.
    pub totals: Totals,
    /// Files moved to the archive.
    pub archived: usize,
    /// Failed files with the OS text; at most 200 are kept.
    pub errors: Vec<(RelPath, String)>,
    /// The dated archive folder, if one was made.
    pub archive_dir: Option<PathBuf>,
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Everything done.
    Done,
    /// Done, but some files failed.
    DoneWithErrors,
    /// Cancelled by the user.
    Cancelled,
    /// The drive went away.
    DriveRemoved,
    /// Not enough space.
    NoSpace {
        /// Bytes needed.
        needed: u64,
        /// Bytes free.
        free: u64,
    },
    /// Waiting for a person to review the plan.
    NeedsReview(ReviewReason),
    /// Failed with a sentence.
    Failed(String),
}
