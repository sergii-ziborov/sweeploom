//! Health, cluster maps, analysis and space classes. Frozen contract (Disks P0).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{DiskId, Extent};
use crate::model_volume::{BitLocker, VolumeId};

/// Health of one disk, read without admin rights where Windows allows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskHealth {
    /// The disk.
    pub disk: DiskId,
    /// Overall verdict.
    pub status: HealthStatus,
    /// Why the status is Warning or Failing.
    pub reasons: Vec<String>,
    /// Temperature now, in degrees Celsius.
    pub temperature_c: Option<i16>,
    /// Warning threshold, in degrees Celsius.
    pub temperature_warn_c: Option<i16>,
    /// Critical threshold, in degrees Celsius.
    pub temperature_crit_c: Option<i16>,
    /// NVMe health log.
    pub nvme: Option<NvmeHealth>,
    /// Reliability counters (needs the Analyze run).
    pub counters: Option<Counters>,
    /// Last optimize statistics per volume.
    pub optimize: Vec<(VolumeId, OptimizeStats)>,
    /// OS-level TRIM is on (`DisableDeleteNotification` is 0).
    pub trim_enabled_os: Option<bool>,
}

/// Overall disk health.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HealthStatus {
    /// Nothing to report.
    Healthy,
    /// Worth attention.
    Warning,
    /// The disk reports it is failing.
    Failing,
    /// Not readable.
    Unknown,
}

/// NVMe SMART / health log (page 2). Data units are 512,000 bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NvmeHealth {
    /// Critical warning bit field.
    pub critical_warning: u8,
    /// Composite temperature in kelvin.
    pub temperature_k: u16,
    /// Available spare, percent.
    pub spare_pct: u8,
    /// Spare threshold, percent.
    pub spare_threshold_pct: u8,
    /// Percentage of rated life used.
    pub used_pct: u8,
    /// Data units read.
    pub data_read_units: u128,
    /// Data units written.
    pub data_written_units: u128,
    /// Power-on hours.
    pub power_on_hours: u128,
    /// Power cycles.
    pub power_cycles: u128,
    /// Unsafe shutdowns.
    pub unsafe_shutdowns: u128,
    /// Media and data integrity errors.
    pub media_errors: u128,
    /// Error log entries.
    pub error_log_entries: u128,
}

/// `MSFT_StorageReliabilityCounter` values (admin: Analyze).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counters {
    /// Highest temperature seen.
    pub temperature_max_c: Option<u16>,
    /// Power-on hours.
    pub power_on_hours: Option<u64>,
    /// Wear, percent.
    pub wear_pct: Option<u8>,
    /// Corrected read errors.
    pub read_errors_corrected: Option<u64>,
    /// Uncorrected read errors.
    pub read_errors_uncorrected: Option<u64>,
    /// Corrected write errors.
    pub write_errors_corrected: Option<u64>,
    /// Uncorrected write errors.
    pub write_errors_uncorrected: Option<u64>,
    /// Start/stop cycles.
    pub start_stop_cycles: Option<u32>,
    /// Load/unload cycles.
    pub load_unload_cycles: Option<u32>,
}

/// Defragmenter statistics from `HKLM\SOFTWARE\Microsoft\Dfrg\Statistics\Volume{guid}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptimizeStats {
    /// Last run, unix milliseconds.
    pub last_run_ms: Option<u64>,
    /// Last full defragmentation, unix milliseconds.
    pub last_full_ms: Option<u64>,
    /// Fragmentation at the last run, percent.
    pub fragmentation_pct: Option<u8>,
    /// Fragmented files at the last run.
    pub fragmented_files: Option<u64>,
    /// Movable files at the last run.
    pub movable_files: Option<u64>,
}

/// Physical cluster map of one volume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterMap {
    /// The volume.
    pub volume: VolumeId,
    /// Clusters on the volume.
    pub total_clusters: u64,
    /// Bytes per cluster.
    pub cluster_bytes: u32,
    /// `clusters::BINS` entries of occupancy 0 to 255. `None` without admin.
    pub bins: Option<Vec<u8>>,
    /// The master file table, in clusters (offset is the LCN).
    pub mft: Option<Extent>,
    /// Files placed on the volume.
    pub files: Vec<Placement>,
    /// Files tried.
    pub sampled: u32,
    /// Files that could not be read.
    pub skipped: u32,
    /// Unix milliseconds when the map was made.
    pub taken_ms: u64,
}

/// Where one file sits on the volume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    /// File path.
    pub path: PathBuf,
    /// Size in bytes.
    pub bytes: u64,
    /// Space class of the file.
    pub class: SpaceClass,
    /// Extents in file order, at most 512.
    pub runs: Vec<Run>,
    /// All extents, counted past the 512 cap.
    pub fragments: u32,
}

/// A run of clusters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Run {
    /// First logical cluster number.
    pub lcn: u64,
    /// Length in clusters.
    pub clusters: u64,
}

/// What the GUI asks the map job to place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleInput {
    /// The volume.
    pub volume: VolumeId,
    /// Folders or files to place, with their class and size.
    pub roots: Vec<(PathBuf, SpaceClass, u64)>,
}

/// Result of Analyze as admin, for one disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analysis {
    /// The disk.
    pub disk: DiskId,
    /// Layout fingerprint the analysis was made on.
    pub fingerprint: String,
    /// Bitmaps per volume (`files` empty, `bins` set).
    pub bitmaps: Vec<(VolumeId, ClusterMap)>,
    /// NVMe health read by the elevated helper, including USB bridge fallbacks.
    #[serde(default)]
    pub nvme: Option<NvmeHealth>,
    /// Reliability counters.
    pub counters: Option<Counters>,
    /// BitLocker state per volume.
    pub bitlocker: Vec<(VolumeId, BitLocker)>,
    /// Dirty bit per volume.
    pub dirty: Vec<(VolumeId, bool)>,
    /// Partition extent, smallest and largest size Windows supports.
    pub supported: Vec<(Extent, u64, u64)>,
}

/// How easy a byte is to give back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpaceClass {
    /// Comes back on its own or is not needed.
    Easy,
    /// Yours to judge.
    Review,
    /// Leave alone.
    Keep(KeepWhy),
    /// Free space.
    Free,
    /// Used bytes the scan could not see.
    Unmeasured,
}

/// Why something is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeepWhy {
    /// Windows, page file, metadata.
    System,
    /// Installed programs and their settings.
    Apps,
    /// Documents, pictures, source, mail.
    UserData,
}

/// A class with its reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// Class.
    pub class: SpaceClass,
    /// One sentence for the tooltip.
    pub reason: String,
    /// What decided it.
    pub source: VerdictSource,
}

/// What produced a verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VerdictSource {
    /// A hard keep rule.
    HardRule,
    /// A Cleanup candidate or native item.
    Cleanup,
    /// A path rule.
    Rule,
    /// The scan's path category.
    Category,
    /// The parent folder's verdict.
    Parent,
    /// Nothing matched.
    Default,
}
