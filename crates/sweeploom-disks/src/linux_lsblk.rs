//! `lsblk -J` output: what Linux knows about partition tables and file systems. Owner: D1.
//!
//! Pure parsing and mapping, tested on every OS with JSON strings.

use std::path::PathBuf;

use serde_json::Value;

use crate::DiskError;
use crate::kinds;
use crate::model::{Bus, PartKind};
use crate::model_volume::FsKind;

/// Columns asked of `lsblk`. Old util-linux (before 2.37) has `MOUNTPOINT`, not `MOUNTPOINTS`.
#[must_use]
pub fn columns(old: bool) -> String {
    let mounts = if old { "MOUNTPOINT" } else { "MOUNTPOINTS" };
    format!("NAME,PATH,TRAN,PTTYPE,PTUUID,PARTTYPE,PARTLABEL,PARTUUID,FSTYPE,LABEL,UUID,{mounts}")
}

/// File system facts of a disk or a partition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LsFs {
    /// `FSTYPE`, such as "ext4" or "ntfs".
    pub fstype: Option<String>,
    /// `LABEL`.
    pub label: String,
    /// Where it is mounted.
    pub mounts: Vec<PathBuf>,
}

/// One partition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LsPart {
    /// Kernel name, "sda1".
    pub name: String,
    /// `/dev/sda1`.
    pub path: String,
    /// `PARTTYPE`: a GUID on GPT, `0x83` on MBR.
    pub parttype: Option<String>,
    /// `PARTLABEL`.
    pub partlabel: String,
    /// `PARTUUID`.
    pub partuuid: Option<String>,
    /// The file system.
    pub fs: LsFs,
}

/// One disk with its partitions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LsDisk {
    /// Kernel name, "sda".
    pub name: String,
    /// `TRAN`: "sata", "nvme", "usb".
    pub tran: Option<String>,
    /// `PTTYPE`: "gpt" or "dos".
    pub pttype: Option<String>,
    /// `PTUUID`: the GPT disk GUID or the MBR signature.
    pub ptuuid: Option<String>,
    /// A file system on the whole disk, when it has no table.
    pub fs: LsFs,
    /// Partitions.
    pub parts: Vec<LsPart>,
}

fn text(node: &Value, key: &str) -> Option<String> {
    node.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn fs_of(node: &Value) -> LsFs {
    let mut mounts: Vec<PathBuf> = node
        .get("mountpoints")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    if mounts.is_empty() {
        mounts.extend(text(node, "mountpoint").map(PathBuf::from));
    }
    LsFs {
        fstype: text(node, "fstype"),
        label: text(node, "label").unwrap_or_default(),
        mounts,
    }
}

fn part_of(node: &Value) -> LsPart {
    LsPart {
        name: text(node, "name").unwrap_or_default(),
        path: text(node, "path").unwrap_or_default(),
        parttype: text(node, "parttype").map(|value| value.to_ascii_lowercase()),
        partlabel: text(node, "partlabel").unwrap_or_default(),
        partuuid: text(node, "partuuid").map(|value| value.to_ascii_lowercase()),
        fs: fs_of(node),
    }
}

/// Parse `lsblk -J` output into disks. Children that are not partitions (LVM, crypt) are kept
/// as partitions only when they carry a `parttype`.
pub fn parse(json: &str) -> Result<Vec<LsDisk>, DiskError> {
    let root: Value = serde_json::from_str(json)
        .map_err(|error| DiskError::Parse(format!("lsblk output not understood: {error}")))?;
    let devices = root
        .get("blockdevices")
        .and_then(Value::as_array)
        .ok_or_else(|| DiskError::Parse("lsblk output has no block devices".to_owned()))?;
    Ok(devices
        .iter()
        .map(|node| LsDisk {
            name: text(node, "name").unwrap_or_default(),
            tran: text(node, "tran").map(|value| value.to_ascii_lowercase()),
            pttype: text(node, "pttype").map(|value| value.to_ascii_lowercase()),
            ptuuid: text(node, "ptuuid").map(|value| value.to_ascii_lowercase()),
            fs: fs_of(node),
            parts: node
                .get("children")
                .and_then(Value::as_array)
                .map(|children| {
                    children
                        .iter()
                        .map(part_of)
                        .filter(|part| part.parttype.is_some())
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect())
}

/// How a disk is attached, from `TRAN` and the kernel name.
#[must_use]
pub fn bus_of(tran: Option<&str>, name: &str) -> Bus {
    match tran {
        Some("nvme") => Bus::Nvme,
        Some("sata" | "ata") => Bus::Sata,
        Some("sas") => Bus::Sas,
        Some("usb") => Bus::Usb,
        Some("mmc" | "sd") => Bus::Sd,
        Some("scsi" | "iscsi" | "fc") => Bus::Scsi,
        Some("virtio") => Bus::Virtual,
        Some(other) => Bus::Other(other.to_owned()),
        None if name.starts_with("nvme") => Bus::Nvme,
        None if name.starts_with("mmcblk") => Bus::Sd,
        None if name.starts_with("vd") || name.starts_with("xvd") => Bus::Virtual,
        None if name.starts_with("md") => Bus::Raid,
        None => Bus::Other("unknown".to_owned()),
    }
}

/// File system family from an `FSTYPE`. ext4, btrfs, xfs and the rest are `Other`.
#[must_use]
pub fn fs_kind(fstype: &str) -> FsKind {
    match fstype {
        "ntfs" | "ntfs3" => FsKind::Ntfs,
        "refs" => FsKind::Refs,
        "vfat" | "fat32" => FsKind::Fat32,
        "fat" | "fat16" | "fat12" | "msdos" => FsKind::Fat,
        "exfat" => FsKind::ExFat,
        "" => FsKind::Raw,
        _ => FsKind::Other,
    }
}

/// `(PartKind, type_id)` from a `PARTTYPE`: a GPT GUID, or an MBR byte like `0x83`.
#[must_use]
pub fn kind_of(parttype: &str) -> (PartKind, String) {
    let lower = parttype.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x")
        && let Ok(byte) = u8::from_str_radix(hex, 16)
    {
        return (kinds::kind_of_mbr(byte), kinds::mbr_type_id(byte));
    }
    (kinds::kind_of_gpt(&lower), lower)
}
