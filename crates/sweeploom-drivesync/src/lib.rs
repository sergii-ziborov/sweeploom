//! Folder sync onto removable drives: plan what changes, run it safely, archive what is replaced.
//!
//! The engine has no GUI and no FFI. The caller supplies a [`TargetFs`] (real or a test double),
//! and addresses the target through paths it has already pinned to one volume.
//!
//! **Contract status (Vault P0):** the types and signatures below are frozen. `plan` and `run`
//! answer [`SyncError::NotBuilt`] until package B1 lands.

mod archive;
mod config;
mod exclude;
mod fs;
mod plan;
mod report;
mod run;
mod types;
mod walk;

pub use archive::prune_archive;
pub use config::{DriveConfig, DriveKey, DriveSyncConfig, LIMITS, Limits, VERSION};
pub use exclude::matches_exclude;
pub use fs::{Entry, Meta, TargetFs, WriteSync};
pub use plan::plan;
pub use report::{Outcome, Progress, RunHooks, RunReport, VaultCheck, VerifyVault};
pub use run::run;
pub use types::{
    Action, ConflictRule, Job, Mode, Plan, ReviewReason, Roots, SkipReason, Source, TargetFsKind,
    Totals, Warning,
};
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
    /// The engine is not built yet (P0 stubs).
    #[error("drive sync is not built yet")]
    NotBuilt,
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    fn job() -> Job {
        Job {
            id: "j-1".into(),
            name: "Work".into(),
            source: Source::Folder("C:\\Work".into()),
            target: "Work".into(),
            mode: Mode::Copy,
            excludes: Vec::new(),
            conflict: ConflictRule::KeepBoth,
            keep_versions: true,
            verify: false,
            enabled: true,
            cloud_files: false,
        }
    }

    struct NoFs;

    impl TargetFs for NoFs {
        fn create_part(&self, _: &std::path::Path) -> std::io::Result<Box<dyn WriteSync>> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
        fn rename(&self, _: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn replace_with_backup(
            &self,
            _: &std::path::Path,
            _: &std::path::Path,
            _: &std::path::Path,
        ) -> std::io::Result<()> {
            Ok(())
        }
        fn remove_file(&self, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn create_dir_all(&self, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn metadata(&self, _: &std::path::Path) -> std::io::Result<Meta> {
            Err(std::io::ErrorKind::NotFound.into())
        }
        fn read_dir(&self, _: &std::path::Path) -> std::io::Result<Vec<Entry>> {
            Ok(Vec::new())
        }
        fn free_space(&self, _: &std::path::Path) -> std::io::Result<u64> {
            Ok(0)
        }
        fn set_mtime(&self, _: &std::path::Path, _: std::time::SystemTime) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn plan_and_run_are_not_built_yet_and_write_nothing() {
        let roots = Roots {
            source: "C:\\Work".into(),
            target: "\\\\?\\Volume{x}\\Sync\\Work".into(),
            meta: "\\\\?\\Volume{x}\\.sweeploom-sync".into(),
            case_insensitive: true,
            fs: TargetFsKind::ExFat,
        };
        let cancel = AtomicBool::new(false);
        let err = plan(&job(), &roots, &NoFs, &cancel).unwrap_err();
        assert!(matches!(err, SyncError::NotBuilt));
        assert!(err.to_string().contains("not built"));
        assert!(prune_archive(&roots.meta, &NoFs, 30, 10, std::time::SystemTime::now()).is_ok());
        assert!(!matches_exclude(
            &["*.tmp".to_owned()],
            &RelPath("a.tmp".into()),
            false
        ));
    }
}
