//! `drive-sync.json` and `drive-sync.local.json` data types (B.3). Validation is in
//! `config_check`, parsing and atomic files in `config_file`.

use std::collections::BTreeMap;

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
    /// Serial numbers this drive had before the person said "use it" for a copy with another
    /// serial, newest first (at most [`SERIAL_HISTORY`]). A stick with one of these is not asked
    /// about again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub serial_history: Vec<u32>,
}

/// How many old serial numbers a drive remembers.
pub const SERIAL_HISTORY: usize = 4;

/// Make `new` the current serial: the old one goes to the front of `history` (no repeats, at
/// most [`SERIAL_HISTORY`]) and `new` leaves it. Does nothing when `new` is already current.
pub fn adopt_serial(serial: &mut u32, history: &mut Vec<u32>, new: u32) {
    if *serial == new {
        return;
    }
    history.retain(|old| *old != new && *old != *serial);
    history.insert(0, *serial);
    history.truncate(SERIAL_HISTORY);
    *serial = new;
}

impl DriveKey {
    /// "Use it" was answered for a drive that has this marker and another serial number.
    pub fn adopt_serial(&mut self, new: u32) {
        adopt_serial(&mut self.serial, &mut self.serial_history, new);
    }
}

/// `local_dir/drive-sync.local.json`: per-PC facts that never roam.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalConfig {
    /// File format version.
    pub version: u32,
    /// Volume GUID path (`\\?\Volume{…}\`) last seen for each drive id on this PC.
    #[serde(default)]
    pub guid_paths: BTreeMap<String, String>,
}

/// `.sweeploom-sync/drive.json` on the drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveMarker {
    /// File format version.
    pub version: u32,
    /// The marker id; matches `DriveKey::marker`.
    pub marker: Uuid,
    /// The drive's name in SweepLoom when the marker was written.
    pub label: String,
    /// When it was written, in milliseconds since the Unix epoch.
    pub created_ms: u64,
}
