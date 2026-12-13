//! macOS backend: `diskutil` in the full edition, `getfsstat` in the Mac App Store edition.
//! Owner: D1.
//!
//! Full edition: `diskutil list -plist` and `diskutil info -plist`, each piped through
//! `plutil -convert json` and parsed with serde_json. The physical APFS partition is the bar
//! segment; its container's volumes are folded into that one `Volume` (names joined, mount
//! points merged). Store edition: no subprocess; the mounted local volumes from `getfsstat` as
//! one pseudo-disk. `build_full` and `build_store` are pure, so tests feed JSON and rows.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::model::{Bus, Disk, DiskId, DiskSnapshot, Extent, Media, Partition, TableStyle};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_volume::{BitLocker, FsKind, HostFacts, Platform, VolFlags, Volume, VolumeId};
use crate::{DiskBackend, DiskError};

#[path = "macos_parse.rs"]
mod parse;
#[path = "macos_sys.rs"]
mod sys;
#[cfg(test)]
#[path = "macos_tests.rs"]
mod tests;

pub use parse::{MacApfsVolume, MacEntry, MacInfo, MacPart};
pub use sys::{FsRow, build_store, health_of};
use sys::{diskutil_json, info_of, statfs_rows};

/// Reads disks on macOS.
pub struct MacBackend {
    /// Mac App Store edition: no subprocess, mounted volumes only.
    pub store: bool,
}

type Usage<'a> = &'a dyn Fn(&Path) -> Option<(u64, u64)>;

fn is_boot(mount: &Path) -> bool {
    mount == Path::new("/") || mount == Path::new("/System/Volumes/Data")
}

fn bus_of(protocol: &str) -> Bus {
    match protocol.to_ascii_lowercase().as_str() {
        "usb" => Bus::Usb,
        "sata" | "sata express" => Bus::Sata,
        "pci-express" | "apple fabric" | "nvme" => Bus::Nvme,
        "secure digital" | "sd" => Bus::Sd,
        "disk image" => Bus::Virtual,
        "" => Bus::Other("unknown".to_owned()),
        other => Bus::Other(other.to_owned()),
    }
}

fn style_of(content: &str) -> TableStyle {
    match content {
        "GUID_partition_scheme" => TableStyle::Gpt,
        "FDisk_partition_scheme" | "Apple_partition_scheme" => TableStyle::Mbr,
        _ => TableStyle::Raw,
    }
}

fn apfs_volume(part: &MacPart, containers: &[&MacEntry], usage: Usage<'_>) -> Option<Volume> {
    let container = containers.iter().find(|c| c.stores.contains(&part.id))?;
    let mounts: Vec<PathBuf> = container
        .volumes
        .iter()
        .filter_map(|v| v.mount.clone())
        .collect();
    let names: Vec<&str> = container.volumes.iter().map(|v| v.name.as_str()).collect();
    let used: u64 = container.volumes.iter().map(|v| v.used).sum();
    let (total, free) = mounts
        .first()
        .and_then(|mount| usage(mount))
        .unwrap_or((part.size, part.size.saturating_sub(used)));
    Some(Volume {
        id: VolumeId(container.id.clone()),
        letters: Vec::new(),
        label: names.join(" · "),
        flags: VolFlags {
            boot: mounts.iter().any(|m| is_boot(m)),
            ..VolFlags::default()
        },
        mount_points: mounts,
        fs: FsKind::Other,
        fs_name: "APFS".to_owned(),
        cluster: 0,
        total,
        free,
        bitlocker: BitLocker::Unknown,
    })
}

fn plain_volume(
    part: &MacPart,
    info: &dyn Fn(&str) -> Option<MacInfo>,
    usage: Usage<'_>,
) -> Option<Volume> {
    let fs_type = info(&part.id)?.fs_type?;
    let (total, free) = part
        .mount
        .as_deref()
        .and_then(usage)
        .unwrap_or((part.size, 0));
    Some(Volume {
        id: VolumeId(part.id.clone()),
        letters: Vec::new(),
        mount_points: part.mount.iter().cloned().collect(),
        label: part.name.clone(),
        fs: parse::fs_kind(&fs_type),
        fs_name: fs_type,
        cluster: 0,
        total,
        free,
        flags: VolFlags {
            boot: part.mount.as_deref().is_some_and(is_boot),
            ..VolFlags::default()
        },
        bitlocker: BitLocker::Unknown,
    })
}

fn disk_of(
    entry: &MacEntry,
    containers: &[&MacEntry],
    info: &dyn Fn(&str) -> Option<MacInfo>,
    usage: Usage<'_>,
) -> Option<Disk> {
    let (number, _) = parse::numbers_of(&entry.id)?;
    let facts = info(&entry.id).unwrap_or_default();
    let style = style_of(&entry.content);
    let mut cursor = 20 * 1024_u64;
    let partitions: Vec<Partition> = entry
        .parts
        .iter()
        .map(|part| {
            let extent = Extent::new(cursor, part.size);
            cursor += part.size;
            let volume =
                apfs_volume(part, containers, usage).or_else(|| plain_volume(part, info, usage));
            Partition {
                number: parse::numbers_of(&part.id)
                    .and_then(|(_, p)| p)
                    .unwrap_or(0),
                extent,
                kind: parse::kind_of(&part.content),
                type_id: part.content.clone(),
                guid: None,
                name: part.name.clone(),
                attributes: 0,
                volume,
            }
        })
        .collect();
    let unique = facts
        .uuid
        .clone()
        .unwrap_or_else(|| format!("raw:{}", entry.id));
    Some(Disk {
        id: DiskId { number, unique },
        model: if facts.model.is_empty() {
            entry.id.clone()
        } else {
            facts.model.clone()
        },
        serial: None,
        firmware: None,
        bus: bus_of(&facts.bus),
        media: facts.solid_state.map_or(
            Media::Unknown,
            |ssd| if ssd { Media::Ssd } else { Media::Hdd },
        ),
        size: entry.size,
        sector: if facts.block > 0 { facts.block } else { 512 },
        physical_sector: None,
        style,
        removable: facts.removable,
        read_only: false,
        offline: false,
        managed: None,
        system_disk: partitions
            .iter()
            .any(|p| p.volume.as_ref().is_some_and(|v| v.flags.boot)),
        trim: None,
        seek_penalty: facts.solid_state.map(|ssd| !ssd),
        free: crate::win::layout::free_extents(entry.size, style, &partitions),
        partitions,
        error: None,
    })
}

/// Join `diskutil list` entries and `diskutil info` answers into a snapshot.
#[must_use]
pub fn build_full(
    entries: &[MacEntry],
    info: &dyn Fn(&str) -> Option<MacInfo>,
    usage: Usage<'_>,
) -> DiskSnapshot {
    let containers: Vec<&MacEntry> = entries
        .iter()
        .filter(|e| e.content == "Apple_APFS_Container" || !e.stores.is_empty())
        .collect();
    let physical = entries
        .iter()
        .filter(|e| !containers.contains(e))
        .filter(|e| !e.parts.is_empty() && info(&e.id).is_none_or(|facts| !facts.virtual_disk));
    let disks: Vec<Disk> = physical
        .filter_map(|entry| disk_of(entry, &containers, info, usage))
        .collect();
    let boot = disks
        .iter()
        .flat_map(|d| &d.partitions)
        .filter_map(|p| p.volume.as_ref())
        .find(|v| v.flags.boot)
        .map(|v| v.id.clone());
    let notes = if disks.is_empty() {
        Vec::new()
    } else {
        vec!["Partition positions are estimated from their order.".to_owned()]
    };
    DiskSnapshot {
        host: HostFacts {
            boot_volume: boot.clone(),
            app_volumes: boot.iter().cloned().collect(),
            profile_volume: boot,
            pagefile_volumes: Vec::new(),
            battery: None,
            platform: Platform::MacFull,
            volumes_incomplete: false,
        },
        disks,
        taken_ms: crate::win::read::now_ms(),
        elevated: false,
        notes,
    }
}

impl DiskBackend for MacBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        if self.store {
            return Ok(build_store(&statfs_rows()));
        }
        let entries = parse::parse_list(&diskutil_json(&["list"])?)?;
        Ok(build_full(&entries, &info_of, &crate::linux::statvfs))
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        if self.store {
            return Err(DiskError::Unsupported(
                "health is not read in the App Store edition",
            ));
        }
        let info = info_of(&format!("disk{}", disk.number)).ok_or(DiskError::NotFound)?;
        Ok(health_of(disk, &info))
    }

    fn place(
        &self,
        _input: &SampleInput,
        _stop: &AtomicBool,
        _progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("the cluster map is Windows only"))
    }

    fn bitmap(&self, _volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("the cluster map is Windows only"))
    }
}
