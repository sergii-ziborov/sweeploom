//! Disks and partitions. Frozen contract (Disks P0).
//!
//! Sizes are bytes (`u64`). Offsets are bytes from the start of the disk. Every type
//! is `Serialize` and `Deserialize` because the elevated helper sends them over a pipe.

use serde::{Deserialize, Serialize};

use crate::model_volume::{HostFacts, Volume};

/// Everything one read of the machine found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiskSnapshot {
    /// Disks, ordered by number.
    pub disks: Vec<Disk>,
    /// Facts about the host that safety rules need.
    pub host: HostFacts,
    /// Unix milliseconds when the read finished.
    pub taken_ms: u64,
    /// This process is elevated.
    pub elevated: bool,
    /// Non-fatal read problems, shown as muted captions.
    pub notes: Vec<String>,
}

/// Stable identity of a disk: its number plus what survives a re-plug.
///
/// `unique` is the GPT disk GUID (lowercase, no braces), or `"mbr:"` plus 8 hex
/// digits of the MBR signature, or `"raw:"` plus the serial for a disk without a table.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiskId {
    /// Number Windows gives the disk. Never used alone as identity.
    pub number: u32,
    /// Identity that survives renumbering.
    pub unique: String,
}

/// One physical disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Disk {
    /// Identity.
    pub id: DiskId,
    /// Vendor and product text.
    pub model: String,
    /// Serial number, when the device reports one.
    pub serial: Option<String>,
    /// Firmware revision.
    pub firmware: Option<String>,
    /// How the disk is attached.
    pub bus: Bus,
    /// SSD or HDD.
    pub media: Media,
    /// Size in bytes.
    pub size: u64,
    /// Logical sector size.
    pub sector: u32,
    /// Physical sector size, when known.
    pub physical_sector: Option<u32>,
    /// Partition table style.
    pub style: TableStyle,
    /// Removable media.
    pub removable: bool,
    /// The disk is read-only.
    pub read_only: bool,
    /// The disk is offline.
    pub offline: bool,
    /// Dynamic disk, Storage Spaces or RAID: shown, never changed.
    pub managed: Option<Managed>,
    /// Holds the EFI partition Windows booted from, or the boot volume.
    pub system_disk: bool,
    /// The device supports TRIM.
    pub trim: Option<bool>,
    /// True when the disk is rotational.
    pub seek_penalty: Option<bool>,
    /// Partitions, sorted by offset.
    pub partitions: Vec<Partition>,
    /// Unallocated gaps of at least 16 MiB, computed and sorted.
    pub free: Vec<Extent>,
    /// The partition table could not be read.
    pub error: Option<String>,
}

/// How a disk is attached.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Bus {
    /// NVMe.
    Nvme,
    /// SATA.
    Sata,
    /// SAS.
    Sas,
    /// SCSI.
    Scsi,
    /// USB.
    Usb,
    /// SD card.
    Sd,
    /// File-backed or hypervisor disk.
    Virtual,
    /// Behind a RAID controller.
    Raid,
    /// Anything else, with the OS name.
    Other(String),
}

/// Kind of storage medium.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Media {
    /// No seek penalty.
    Ssd,
    /// Rotational.
    Hdd,
    /// The device did not say.
    Unknown,
}

/// Partition table style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TableStyle {
    /// GUID partition table.
    Gpt,
    /// Master boot record.
    Mbr,
    /// No partition table.
    Raw,
}

/// Disks SweepLoom shows but never changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Managed {
    /// Windows dynamic disk.
    Dynamic,
    /// Storage Spaces.
    StorageSpaces,
    /// RAID member.
    Raid,
}

/// A byte range on a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Extent {
    /// First byte.
    pub offset: u64,
    /// Length in bytes.
    pub size: u64,
}

impl Extent {
    /// A range.
    #[must_use]
    pub const fn new(offset: u64, size: u64) -> Self {
        Self { offset, size }
    }

    /// First byte after the range.
    #[must_use]
    pub const fn end(&self) -> u64 {
        self.offset.saturating_add(self.size)
    }
}

/// One partition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Partition {
    /// Number as Windows counts it (1-based). Never used alone as identity.
    pub number: u32,
    /// Where it sits on the disk.
    pub extent: Extent,
    /// What it is for.
    pub kind: PartKind,
    /// GPT type GUID (lowercase) or `"mbr:0x07"`.
    pub type_id: String,
    /// GPT partition GUID.
    pub guid: Option<String>,
    /// GPT name, such as "Basic data partition".
    pub name: String,
    /// GPT attribute bits.
    pub attributes: u64,
    /// The volume on it, when Windows mounts one.
    pub volume: Option<Volume>,
}

/// What a partition is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartKind {
    /// EFI system partition.
    Efi,
    /// Microsoft reserved partition.
    Msr,
    /// Windows recovery.
    Recovery,
    /// Ordinary data (NTFS, FAT, exFAT, ReFS).
    Basic,
    /// MBR extended container.
    Extended,
    /// Dynamic disk metadata.
    LdmMetadata,
    /// Dynamic disk data.
    LdmData,
    /// Storage Spaces member.
    StorageSpaces,
    /// A file system Windows cannot read.
    Foreign(ForeignFs),
    /// Not recognized.
    Unknown,
}

/// File systems of other operating systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForeignFs {
    /// Linux filesystem.
    Linux,
    /// Linux swap.
    LinuxSwap,
    /// Linux LVM.
    LinuxLvm,
    /// APFS or HFS+.
    Apple,
    /// FreeBSD.
    Bsd,
    /// ChromeOS kernel.
    ChromeOs,
    /// Anything else foreign.
    Other,
}
