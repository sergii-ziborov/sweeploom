//! Volumes and host facts. Frozen contract (Disks P0), part of section 4 of the spec.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// `\\?\Volume{guid}\` on Windows, a device path on Linux, a BSD name on macOS.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VolumeId(pub String);

/// A mounted (or mountable) file system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Volume {
    /// Identity.
    pub id: VolumeId,
    /// Drive letters, such as `'C'`.
    pub letters: Vec<char>,
    /// Folder mount points.
    pub mount_points: Vec<PathBuf>,
    /// Volume label.
    pub label: String,
    /// File system family.
    pub fs: FsKind,
    /// File system name as the OS spells it, such as "NTFS".
    pub fs_name: String,
    /// Bytes per cluster; 0 when unknown.
    pub cluster: u32,
    /// Total bytes; 0 when unreadable.
    pub total: u64,
    /// Free bytes; 0 when unreadable.
    pub free: u64,
    /// What the host uses the volume for.
    pub flags: VolFlags,
    /// BitLocker state.
    pub bitlocker: BitLocker,
}

/// File system family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FsKind {
    /// NTFS.
    Ntfs,
    /// ReFS.
    Refs,
    /// FAT32.
    Fat32,
    /// FAT12 or FAT16.
    Fat,
    /// exFAT.
    ExFat,
    /// No file system.
    Raw,
    /// Known to the OS, not special-cased here.
    Other,
    /// The OS could not read it (locked, damaged).
    Unreadable,
}

/// What the host uses a volume for. Safety rules read these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VolFlags {
    /// Windows volume (holds `\Windows`).
    pub boot: bool,
    /// EFI or active system partition.
    pub system: bool,
    /// Holds a page file.
    pub pagefile: bool,
    /// Holds the hibernation file.
    pub hibernation: bool,
    /// SweepLoom's executable or its app data lives here.
    pub app: bool,
    /// The user's profile folder lives here.
    pub profile: bool,
    /// Mounted read-only.
    pub read_only: bool,
}

/// BitLocker state of a volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BitLocker {
    /// Protection is off.
    Off,
    /// Protection is on and the volume is unlocked.
    On,
    /// Locked.
    Locked,
    /// Not known without admin rights.
    Unknown,
}

/// Facts about the host that safety rules need.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostFacts {
    /// Volume holding the running Windows.
    pub boot_volume: Option<VolumeId>,
    /// Volumes holding SweepLoom's executable or app data.
    pub app_volumes: Vec<VolumeId>,
    /// Volume holding the user's profile.
    pub profile_volume: Option<VolumeId>,
    /// Volumes that hold a page file.
    pub pagefile_volumes: Vec<VolumeId>,
    /// Battery state; `None` on desktops.
    pub battery: Option<Battery>,
    /// Which platform read this.
    pub platform: Platform,
    /// Some volume could not be placed on its partition (the list failed, or a volume
    /// refused the query). A partition without a volume is then not known to be empty.
    #[serde(default)]
    pub volumes_incomplete: bool,
}

/// Battery state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    /// Running on battery, not on the charger.
    pub on_battery: bool,
    /// Charge, 0 to 100.
    pub percent: u8,
}

/// Platform and edition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Platform {
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// macOS, full edition.
    MacFull,
    /// macOS, Mac App Store edition.
    MacStore,
}
