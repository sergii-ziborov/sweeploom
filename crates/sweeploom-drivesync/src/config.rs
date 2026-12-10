//! `drive-sync.json` data types. No validation yet (package B1 adds it); file I/O is B3.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::types::Job;

/// Format version of `drive-sync.json`.
pub const VERSION: u32 = 1;

/// Hard limits applied on load and save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Drives.
    pub drives: usize,
    /// Jobs per drive.
    pub jobs: usize,
    /// Exclude patterns per job.
    pub excludes: usize,
}

/// The limits of the spec: 16 drives, 32 jobs per drive, 64 patterns per job.
pub const LIMITS: Limits = Limits {
    drives: 16,
    jobs: 32,
    excludes: 64,
};

/// The whole file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveSyncConfig {
    /// File format version.
    pub version: u32,
    /// Configured drives.
    pub drives: Vec<DriveConfig>,
}

impl Default for DriveSyncConfig {
    fn default() -> Self {
        Self {
            version: VERSION,
            drives: Vec::new(),
        }
    }
}

/// One configured drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveConfig {
    /// Stable id, such as `d-5f2c41d0`.
    pub id: String,
    /// Name shown in the UI.
    pub name: String,
    /// How the drive is recognized.
    pub key: DriveKey,
    /// Folder on the drive that holds the job targets.
    pub root_dir: String,
    /// Start the jobs when the drive is connected.
    pub auto_start: bool,
    /// Lock this PC when the drive is removed.
    pub lock_on_removal: bool,
    /// Also lock the vault when the drive is removed.
    pub lock_vault_on_removal: bool,
    /// Sync jobs.
    pub jobs: Vec<Job>,
}

/// Identity of a drive. The letter is never part of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveKey {
    /// Volume serial number.
    pub serial: u32,
    /// Marker written to `.sweeploom-sync/drive.json`.
    pub marker: Uuid,
    /// Volume label when the drive was added.
    pub label: String,
    /// File system name.
    pub fs: String,
    /// Size in bytes.
    pub size: u64,
    /// Matched by serial, size and file system only (no marker could be written).
    pub serial_only: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ConflictRule, Mode, Source};

    const SAMPLE: &str = r#"{ "version": 1,
      "drives": [ {
        "id": "d-5f2c41d0", "name": "Backup-64",
        "key": { "serial": 2050824688, "marker": "5f2c41d0-7a6b-4e81-9a3d-0123456789ab",
                 "label": "BACKUP-64", "fs": "exFAT", "size": 64021856256, "serial_only": false },
        "root_dir": "SweepLoom Sync",
        "auto_start": true, "lock_on_removal": false, "lock_vault_on_removal": true,
        "jobs": [ { "id": "j-1a2b3c4d", "name": "Work", "source": { "folder": "C:\\Users\\me\\Documents\\Work" },
                    "target": "Work", "mode": "copy", "excludes": ["Thumbs.db", "~$*"],
                    "conflict": "keep_both", "keep_versions": true, "verify": false, "enabled": true },
                  { "id": "j-vault", "name": "Vault", "source": "vault", "target": "", "mode": "mirror",
                    "excludes": [], "conflict": "source_wins", "keep_versions": true, "verify": true, "enabled": true } ] } ] }"#;

    #[test]
    fn the_sample_file_of_the_spec_parses_and_round_trips() {
        let config: DriveSyncConfig = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(config.version, VERSION);
        let drive = &config.drives[0];
        assert_eq!(drive.key.serial, 2_050_824_688);
        assert!(drive.auto_start && !drive.lock_on_removal && drive.lock_vault_on_removal);
        let work = &drive.jobs[0];
        assert_eq!(
            work.source,
            Source::Folder("C:\\Users\\me\\Documents\\Work".into())
        );
        assert_eq!(
            (work.mode, work.conflict),
            (Mode::Copy, ConflictRule::KeepBoth)
        );
        assert!(!work.cloud_files, "a missing field means off");
        assert_eq!(drive.jobs[1].source, Source::Vault);
        assert_eq!(drive.jobs[1].mode, Mode::Mirror);
        let again: DriveSyncConfig =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(again, config);
    }

    #[test]
    fn the_limits_are_the_spec_numbers() {
        assert_eq!((LIMITS.drives, LIMITS.jobs, LIMITS.excludes), (16, 32, 64));
        assert!(DriveSyncConfig::default().drives.is_empty());
    }
}
