//! Jobs, plans, hooks and reports. Frozen contract (Vault P0).

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::walk::RelPath;

/// One sync job of a drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Stable id, such as `j-1a2b3c4d`.
    pub id: String,
    /// Name shown in the UI.
    pub name: String,
    /// What is copied.
    pub source: Source,
    /// Relative folder under the drive's root directory. Empty for the vault job.
    pub target: String,
    /// Copy or Mirror.
    pub mode: Mode,
    /// Exclude patterns.
    pub excludes: Vec<String>,
    /// What to do when both sides changed.
    pub conflict: ConflictRule,
    /// Move replaced and deleted files to the archive.
    pub keep_versions: bool,
    /// Read every copy back and compare hashes.
    pub verify: bool,
    /// The job runs.
    pub enabled: bool,
    /// Download cloud-only files first. Default off.
    #[serde(default)]
    pub cloud_files: bool,
}

/// What a job copies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A folder on this PC.
    Folder(PathBuf),
    /// The encrypted vault file.
    Vault,
}

/// How deletions are treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Copy and update; never delete on the target.
    Copy,
    /// Also move files that left the source into the archive.
    Mirror,
}

/// What to do when both sides changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictRule {
    /// Keep the target copy next to the new file.
    KeepBoth,
    /// The source replaces it (the old one is archived).
    SourceWins,
    /// Leave both as they are.
    Skip,
}

/// Where a job reads and writes. The target and meta paths go through the volume GUID path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    /// Source folder.
    pub source: PathBuf,
    /// Target folder on the drive.
    pub target: PathBuf,
    /// `.sweeploom-sync` on the drive.
    pub meta: PathBuf,
    /// True for every Windows target.
    pub case_insensitive: bool,
    /// File system of the target.
    pub fs: TargetFsKind,
}

/// File system family of the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFsKind {
    /// NTFS.
    Ntfs,
    /// exFAT.
    ExFat,
    /// FAT32.
    Fat32,
    /// Anything else.
    Other,
}

/// What a run will do.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Job id.
    pub job: String,
    /// Actions in order.
    pub actions: Vec<Action>,
    /// Counts and bytes.
    pub totals: Totals,
    /// Things worth a line in the preview.
    pub warnings: Vec<Warning>,
    /// Why the plan needs a person to look first.
    pub review: Option<ReviewReason>,
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Create a folder.
    MkDir {
        /// Path under the target.
        rel: RelPath,
    },
    /// New on the target.
    Copy {
        /// Path.
        rel: RelPath,
        /// Size in bytes.
        size: u64,
        /// Source modification time.
        mtime: SystemTime,
    },
    /// Replace an older copy.
    Update {
        /// Path.
        rel: RelPath,
        /// Size in bytes.
        size: u64,
        /// Source modification time.
        mtime: SystemTime,
        /// Move the old copy to the archive first.
        archive: bool,
    },
    /// Both sides changed.
    Conflict {
        /// Path.
        rel: RelPath,
        /// How it is resolved.
        resolution: ConflictRule,
    },
    /// Rename on the target to the source's letter case.
    CaseRename {
        /// Old name.
        from: RelPath,
        /// New name.
        to: RelPath,
    },
    /// Mirror only: move to the archive.
    Delete {
        /// Path.
        rel: RelPath,
    },
    /// Not copied.
    Skip {
        /// Path.
        rel: RelPath,
        /// Why.
        reason: SkipReason,
    },
}

/// Why a file is not copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Matches an exclude pattern.
    Excluded,
    /// A symlink or junction.
    Symlink,
    /// Could not be read, with the OS text.
    Unreadable(String),
    /// Larger than the target file system allows.
    TooLargeForFs,
    /// The name is not valid on the target.
    NameInvalidOnTarget,
    /// Two source names differ only in case.
    CaseCollision,
    /// Changed while being copied.
    SourceChanging,
    /// A cloud placeholder that is not downloaded.
    CloudOnly,
}

/// Why a plan needs a person to look at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewReason {
    /// The first Mirror run.
    FirstMirror,
    /// Many deletions.
    ManyDeletes {
        /// Files to delete.
        files: usize,
        /// Share of the target, percent.
        pct: u8,
    },
    /// Many changes.
    ManyChanges {
        /// Files to change.
        files: usize,
        /// Share of the source, percent.
        pct: u8,
    },
    /// The source is empty.
    EmptySource,
    /// The manifest on the drive is gone.
    ManifestMissing,
}

/// Counts of a plan or run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// New files.
    pub copy_files: usize,
    /// Bytes of new files.
    pub copy_bytes: u64,
    /// Replaced files.
    pub update_files: usize,
    /// Bytes of replaced files.
    pub update_bytes: u64,
    /// Files moved to the archive by Mirror.
    pub delete_files: usize,
    /// Conflicts.
    pub conflicts: usize,
    /// Skipped files.
    pub skipped: usize,
}

/// A line for the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The sentence.
    pub text: String,
    /// The file it is about, if any.
    pub rel: Option<RelPath>,
}
