//! `diskutil -plist` output converted to JSON by `plutil`: parsing and mapping. Owner: D1.
//!
//! Pure functions over JSON strings, tested on every OS.

use std::path::PathBuf;

use serde_json::Value;

use crate::DiskError;
use crate::model::{ForeignFs, PartKind};
use crate::model_volume::FsKind;

/// One partition of a physical disk, from `diskutil list`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacPart {
    /// "disk0s2".
    pub id: String,
    /// "Apple_APFS", "EFI", "Microsoft Basic Data".
    pub content: String,
    /// Bytes.
    pub size: u64,
    /// Volume name, when it has one.
    pub name: String,
    /// Where it is mounted.
    pub mount: Option<PathBuf>,
}

/// An APFS volume inside a container.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacApfsVolume {
    /// Volume name.
    pub name: String,
    /// Where it is mounted.
    pub mount: Option<PathBuf>,
    /// Bytes in use.
    pub used: u64,
}

/// A whole disk or an APFS container, from `diskutil list`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacEntry {
    /// "disk0".
    pub id: String,
    /// Bytes.
    pub size: u64,
    /// "GUID_partition_scheme", "Apple_APFS_Container".
    pub content: String,
    /// Partitions of a physical disk.
    pub parts: Vec<MacPart>,
    /// Volumes of a container.
    pub volumes: Vec<MacApfsVolume>,
    /// Physical partitions a container sits on ("disk0s2").
    pub stores: Vec<String>,
}

/// What `diskutil info` said about a disk or a volume.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacInfo {
    /// `MediaName`.
    pub model: String,
    /// `BusProtocol`.
    pub bus: String,
    /// `SolidState`.
    pub solid_state: Option<bool>,
    /// Removable media.
    pub removable: bool,
    /// `SMARTStatus`.
    pub smart: Option<String>,
    /// `DeviceBlockSize`.
    pub block: u32,
    /// `DiskUUID`.
    pub uuid: Option<String>,
    /// `FilesystemType`.
    pub fs_type: Option<String>,
    /// The disk is virtual: a disk image or an APFS container.
    pub virtual_disk: bool,
}

fn text(node: &Value, key: &str) -> String {
    node.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn number(node: &Value, key: &str) -> u64 {
    node.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn mount(node: &Value) -> Option<PathBuf> {
    Some(text(node, "MountPoint"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Parse `diskutil list -plist` (as JSON) into whole disks and containers.
pub fn parse_list(json: &str) -> Result<Vec<MacEntry>, DiskError> {
    let root: Value = serde_json::from_str(json)
        .map_err(|error| DiskError::Parse(format!("diskutil output not understood: {error}")))?;
    let entries = root
        .get("AllDisksAndPartitions")
        .and_then(Value::as_array)
        .ok_or_else(|| DiskError::Parse("diskutil listed no disks".to_owned()))?;
    let list = |node: &Value, key: &str| node.get(key).and_then(Value::as_array).cloned();
    Ok(entries
        .iter()
        .map(|node| MacEntry {
            id: text(node, "DeviceIdentifier"),
            size: number(node, "Size"),
            content: text(node, "Content"),
            parts: list(node, "Partitions")
                .unwrap_or_default()
                .iter()
                .map(|part| MacPart {
                    id: text(part, "DeviceIdentifier"),
                    content: text(part, "Content"),
                    size: number(part, "Size"),
                    name: text(part, "VolumeName"),
                    mount: mount(part),
                })
                .collect(),
            volumes: list(node, "APFSVolumes")
                .unwrap_or_default()
                .iter()
                .map(|volume| MacApfsVolume {
                    name: text(volume, "VolumeName"),
                    mount: mount(volume),
                    used: number(volume, "CapacityInUse"),
                })
                .collect(),
            stores: list(node, "APFSPhysicalStores")
                .unwrap_or_default()
                .iter()
                .map(|store| text(store, "DeviceIdentifier"))
                .collect(),
        })
        .collect())
}

/// Parse `diskutil info -plist` (as JSON).
pub fn parse_info(json: &str) -> Result<MacInfo, DiskError> {
    let node: Value = serde_json::from_str(json)
        .map_err(|error| DiskError::Parse(format!("diskutil output not understood: {error}")))?;
    let flag = |key: &str| node.get(key).and_then(Value::as_bool);
    let smart = text(&node, "SMARTStatus");
    let fs_type = text(&node, "FilesystemType");
    let uuid = text(&node, "DiskUUID");
    Ok(MacInfo {
        model: text(&node, "MediaName"),
        bus: text(&node, "BusProtocol"),
        solid_state: flag("SolidState"),
        removable: flag("Removable")
            .or(flag("RemovableMedia"))
            .unwrap_or(false),
        smart: (!smart.is_empty()).then_some(smart),
        block: u32::try_from(number(&node, "DeviceBlockSize")).unwrap_or(0),
        uuid: (!uuid.is_empty()).then(|| uuid.to_ascii_lowercase()),
        fs_type: (!fs_type.is_empty()).then_some(fs_type),
        virtual_disk: text(&node, "VirtualOrPhysical").eq_ignore_ascii_case("virtual"),
    })
}

/// The number in "disk12" or "disk12s3": `(disk, partition)`.
#[must_use]
pub fn numbers_of(id: &str) -> Option<(u32, Option<u32>)> {
    let rest = id.strip_prefix("disk")?;
    let (disk, part) = match rest.split_once('s') {
        Some((disk, part)) => (disk, Some(part.parse().ok()?)),
        None => (rest, None),
    };
    Some((disk.parse().ok()?, part))
}

/// Partition kind from a `diskutil` content string.
#[must_use]
pub fn kind_of(content: &str) -> PartKind {
    match content {
        "EFI" => PartKind::Efi,
        "Microsoft Reserved" => PartKind::Msr,
        "Apple_APFS_ISC" | "Apple_APFS_Recovery" | "Apple_Boot" => PartKind::Recovery,
        "Apple_APFS" | "Apple_HFS" | "Apple_HFSX" => PartKind::Foreign(ForeignFs::Apple),
        "Linux Filesystem" | "Linux_Ext4" => PartKind::Foreign(ForeignFs::Linux),
        "Microsoft Basic Data"
        | "Windows_NTFS"
        | "DOS_FAT_32"
        | "DOS_FAT_16"
        | "Windows_FAT_32"
        | "Windows_FAT_16"
        | "DOS_FAT_12" => PartKind::Basic,
        _ => PartKind::Unknown,
    }
}

/// File system family from `FilesystemType` of `diskutil info`.
#[must_use]
pub fn fs_kind(fs_type: &str) -> FsKind {
    match fs_type {
        "msdos" => FsKind::Fat32,
        "exfat" => FsKind::ExFat,
        "ntfs" => FsKind::Ntfs,
        "" => FsKind::Raw,
        _ => FsKind::Other,
    }
}
