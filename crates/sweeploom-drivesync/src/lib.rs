//! Folder sync onto removable drives: plan what changes, run it safely, archive what is replaced.
//!
//! The engine has no GUI and no FFI. The caller supplies a [`TargetFs`] (real or a test double),
//! and addresses the target through paths it has already pinned to one volume (B.2).
//!
//! - [`plan`] diffs source, target and the drive's manifest and applies the review gates.
//! - [`run`] executes a plan with yank-safe writes; every overwrite and delete is archived first.
//! - [`check_config`] and friends validate `drive-sync.json` (B.3).

mod archive;
mod clock;
mod config;
mod config_check;
mod config_file;
mod copy;
mod diff;
mod exclude;
mod fold;
mod fs;
mod hash;
mod manifest;
mod names;
mod plan;
mod report;
mod review;
mod roots;
mod run;
mod run_state;
mod source;
mod target;
mod types;
mod vault_job;
mod vault_keep;
mod vault_strip;
mod vault_strip_lock;
mod vault_strip_settle;
mod vault_strip_walk;
mod walk;

#[cfg(test)]
mod tests_basic;
#[cfg(test)]
mod tests_config;
#[cfg(test)]
mod tests_conflict;
#[cfg(test)]
mod tests_flaky;
#[cfg(test)]
mod tests_rules;
#[cfg(test)]
mod tests_util;
#[cfg(test)]
mod tests_vault;
#[cfg(test)]
mod tests_vault_folder;
#[cfg(test)]
mod tests_vault_leftover;
#[cfg(test)]
mod tests_vault_lock;
#[cfg(test)]
mod tests_vault_rewrite;
#[cfg(test)]
mod tests_vault_scan;
#[cfg(test)]
mod tests_vault_strip;
#[cfg(test)]
mod tests_yank;

pub use archive::prune_archive;
pub use config::{
    DriveConfig, DriveKey, DriveMarker, DriveSyncConfig, LIMITS, Limits, LocalConfig,
    SERIAL_HISTORY, VERSION, adopt_serial,
};
pub use config_check::{
    Field, Problem, check_config, check_drive, check_id, check_rel_dir, default_target,
    targets_overlap, unique_target,
};
pub use config_file::{
    ConfigError, LoadedConfig, bad_path, load_config, load_local, parse_config, save_config,
    save_local,
};
pub use exclude::{DEFAULT_EXCLUDES, matches_exclude};
pub use fs::{Entry, Meta, StdFs, TargetFs, WriteSync};
pub use plan::plan;
pub use report::{Outcome, PrepareVault, Progress, RunHooks, RunReport, VaultCheck, VerifyVault};
pub use run::run;
pub use types::{
    Action, ConflictRule, Job, Mode, Plan, ReviewReason, Roots, SkipReason, Source, TargetFsKind,
    Totals, Warning,
};
pub use vault_job::{UnverifiedCheck, confirm_unverified};
pub use vault_keep::{VaultBackup, vault_backups};
pub use vault_strip::{StripReport, StripScope, strip_vault_copies};
pub use walk::RelPath;

/// Why planning or running failed.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// The source folder is gone or unreadable. Nothing was written.
    #[error("the source folder is missing")]
    SourceMissing,
    /// The target is not the drive the job was made for.
    #[error("the drive is not the one this job is for")]
    TargetMismatch,
    /// The target does not have room.
    #[error("not enough free space: {needed} bytes needed, {free} free")]
    NoSpace {
        /// Bytes the run needs.
        needed: u64,
        /// Bytes free on the target.
        free: u64,
    },
    /// An I/O error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The manifest on the drive is unusable.
    #[error("sync manifest: {0}")]
    Manifest(String),
    /// A setting is not allowed.
    #[error("invalid setting: {0}")]
    InvalidConfig(String),
    /// Cancelled by the caller.
    #[error("cancelled")]
    Cancelled,
    /// Kept from the P0 contract; the built engine never returns it.
    #[error("drive sync is not built yet")]
    NotBuilt,
}
