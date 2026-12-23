//! Operations and safety verdict types. Frozen contract (Disks P0). Package D2 fills in
//! the behavior; the shapes do not change. Plans and helper events are in model_plan.

use serde::{Deserialize, Serialize};

use crate::model::{Disk, DiskId, Extent, Partition};
use crate::model_volume::VolumeId;

/// The kinds of operation a button can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OpClass {
    /// Read-only file system scan.
    Check,
    /// Repair the file system.
    Repair,
    /// Defragment (HDD) or TRIM (SSD).
    Optimize,
    /// Erase and create a file system.
    Format,
    /// Remove the partition.
    Delete,
    /// Create a partition and file system in free space.
    NewVolume,
    /// Make a partition smaller.
    Shrink,
    /// Make a partition larger.
    Extend,
    /// Change the drive letter.
    Letter,
    /// Change the volume label.
    Label,
    /// Read admin-only facts once.
    Analyze,
    /// Copy every byte to another physical disk.
    Clone,
}

/// How a repair runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RepairMode {
    /// Scan only.
    Scan,
    /// Fix errors while mounted.
    SpotFix,
    /// Schedule a check for the next restart.
    AtRestart,
}

/// How an optimize runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OptimizeMode {
    /// Report fragmentation.
    Analyze,
    /// Defragment.
    Defrag,
    /// Send TRIM for free space.
    Retrim,
}

/// File systems the Format and New volume forms offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FsChoice {
    /// NTFS.
    Ntfs,
    /// exFAT.
    ExFat,
    /// FAT32.
    Fat32,
}

/// One operation with its parameters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    /// `Repair-Volume -Scan`.
    Check,
    /// Repair in a mode.
    Repair {
        /// How it runs.
        mode: RepairMode,
    },
    /// Optimize in a mode.
    Optimize {
        /// How it runs.
        mode: OptimizeMode,
    },
    /// Format a volume.
    Format {
        /// New file system.
        fs: FsChoice,
        /// New label.
        label: String,
        /// Quick format.
        quick: bool,
        /// Allocation unit in bytes; `None` for the default.
        unit: Option<u32>,
    },
    /// Delete the partition.
    Delete,
    /// Create a volume in free space.
    NewVolume {
        /// Where it goes.
        extent: Extent,
        /// File system.
        fs: FsChoice,
        /// Label.
        label: String,
        /// Drive letter.
        letter: Option<char>,
    },
    /// Shrink or extend, by comparing with the current size.
    Resize {
        /// New partition size in bytes.
        new_size: u64,
    },
    /// Set or remove the drive letter.
    SetLetter {
        /// New letter, or `None` to remove it.
        letter: Option<char>,
    },
    /// Set the label.
    SetLabel {
        /// New label.
        label: String,
    },
    /// Read admin-only facts.
    Analyze,
    /// Copy the whole disk to another disk. `None` is only valid while editing the form.
    Clone {
        /// Disk that will be completely overwritten.
        destination: Option<DiskId>,
    },
}

/// What an op acts on. Resolved again by `(disk.unique, extent)` in the helper, never by number alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The disk.
    pub disk: DiskId,
    /// The partition or free extent.
    pub extent: Extent,
    /// The volume, when there is one.
    pub volume: Option<VolumeId>,
}

/// Where a selection sits, for safety checks.
#[derive(Clone, Copy, Debug)]
pub enum Spot<'a> {
    /// A partition of a disk.
    Partition(&'a Disk, &'a Partition),
    /// Unallocated space on a disk.
    Free(&'a Disk, Extent),
    /// A whole disk.
    Disk(&'a Disk),
}

/// What the safety table says about an op on a spot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allow {
    /// Allowed with an ordinary confirm.
    Yes,
    /// Allowed when the user types this text.
    Typed(String),
    /// Allowed for a new size inside the bounds.
    Bounded {
        /// Smallest new size in bytes.
        min: u64,
        /// Largest new size in bytes.
        max: u64,
        /// The bounds come from Windows, not from an estimate.
        exact: bool,
    },
    /// Not allowed.
    No(Block),
}

/// A refusal: the rule and a sentence for the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// Which rule refused.
    pub rule: Rule,
    /// One sentence for the user.
    pub text: String,
}

/// Safety rules, one per refusal reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rule {
    /// EFI system partition.
    Efi,
    /// Microsoft reserved partition.
    Msr,
    /// Recovery or OEM partition.
    Recovery,
    /// Windows boot volume.
    Boot,
    /// The volume SweepLoom runs from.
    App,
    /// The user profile volume.
    Profile,
    /// A volume with a page file.
    Pagefile,
    /// A volume with the hibernation file.
    Hibernation,
    /// BitLocker locked.
    BitLockerLocked,
    /// BitLocker on.
    BitLockerOn,
    /// Dynamic disk, Storage Spaces or RAID.
    Managed,
    /// The disk is offline.
    Offline,
    /// The disk or volume is read-only.
    ReadOnly,
    /// Foreign partition on a disk the PC may boot from.
    ForeignOnSystemDisk,
    /// A file system Windows cannot read.
    ForeignFs,
    /// A partition with no file system.
    NoFileSystem,
    /// An MBR disk already has four partitions.
    MbrFull,
    /// Extend with no free space next to the partition.
    NoAdjacentFree,
    /// New size outside the supported bounds.
    OutOfBounds,
    /// The layout changed since the plan was made.
    LayoutChanged,
    /// Programs are using the volume.
    InUse,
    /// On battery and low.
    OnBattery,
    /// Another operation is running.
    Busy,
    /// The Mac App Store edition cannot change disks.
    Store,
    /// Only Windows changes disks.
    NotWindows,
    /// The volume hosts a virtual disk.
    VirtualHost,
    /// The label is not valid for the file system.
    BadLabel,
    /// The typed text does not match.
    BadToken,
    /// The file system does not support the operation.
    Unsupported,
}

/// One line of the checks list in a dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// The rule checked.
    pub rule: Rule,
    /// It passed.
    pub ok: bool,
    /// What was checked, in a sentence.
    pub text: String,
}
