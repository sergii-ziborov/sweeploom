//! Builders for the fake machine's partitions, volumes and disks.

use crate::model::{Bus, Disk, DiskId, Extent, Media, PartKind, Partition, TableStyle};
use crate::model_volume::{BitLocker, FsKind, VolFlags, Volume, VolumeId};

/// Volume id for fake volume number `n`.
pub(crate) fn new_volume_id(n: u32) -> VolumeId {
    volume_id(n)
}

pub(crate) fn volume_id(n: u32) -> VolumeId {
    VolumeId(format!(
        "\\\\?\\Volume{{6f0c2a10-5d1e-4c7a-9b3e-00000000{n:04x}}}\\"
    ))
}

pub(crate) fn part(
    number: u32,
    offset: u64,
    size: u64,
    kind: PartKind,
    type_id: &str,
    name: &str,
    volume: Option<Volume>,
) -> Partition {
    Partition {
        number,
        extent: Extent::new(offset, size),
        kind,
        type_id: type_id.to_owned(),
        guid: Some(format!(
            "0b7e1c20-3a4d-4f6b-8c9a-{:012x}",
            u64::from(number) * 977
        )),
        name: name.to_owned(),
        attributes: if kind == PartKind::Recovery {
            0x8000_0000_0000_0001
        } else {
            0
        },
        volume,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn vol(
    id: VolumeId,
    letter: Option<char>,
    label: &str,
    fs: FsKind,
    fs_name: &str,
    cluster: u32,
    (total, used): (u64, u64),
    flags: VolFlags,
) -> Volume {
    Volume {
        id,
        letters: letter.into_iter().collect(),
        mount_points: letter
            .into_iter()
            .map(|letter| format!("{letter}:\\").into())
            .collect(),
        label: label.to_owned(),
        fs,
        fs_name: fs_name.to_owned(),
        cluster,
        total,
        free: total - used,
        flags,
        bitlocker: BitLocker::Off,
    }
}

pub(crate) fn disk_base(
    number: u32,
    unique: &str,
    model: &str,
    bus: Bus,
    media: Media,
    size: u64,
) -> Disk {
    Disk {
        id: DiskId {
            number,
            unique: unique.to_owned(),
        },
        model: model.to_owned(),
        serial: Some(format!("FAKE{number:04}SERIAL")),
        firmware: Some("1B2QJXD7".to_owned()),
        bus,
        media,
        size,
        sector: 512,
        physical_sector: Some(4096),
        style: TableStyle::Gpt,
        removable: false,
        read_only: false,
        offline: false,
        managed: None,
        system_disk: false,
        trim: Some(media == Media::Ssd),
        seek_penalty: Some(media == Media::Hdd),
        partitions: Vec::new(),
        free: Vec::new(),
        error: None,
    }
}
