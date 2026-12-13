//! Linux backend: sysfs and `lsblk`, read-only. Owner: D1.
//!
//! Disks and partitions come from `/sys/block`, partition tables and file systems from
//! `lsblk -J`, space from `statvfs`. `build` is pure over those inputs, so tests feed a sysfs
//! tree built in a temp folder and JSON strings.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::model::{
    Disk, DiskId, DiskSnapshot, Extent, Managed, Media, PartKind, Partition, TableStyle,
};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_volume::{Battery, BitLocker, HostFacts, Platform, VolFlags, Volume, VolumeId};
use crate::{DiskBackend, DiskError};

#[path = "linux_lsblk.rs"]
mod lsblk;
#[path = "linux_sys.rs"]
mod sys;
#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;

pub use lsblk::{LsDisk, LsFs, LsPart};
use sys::is_root;
pub(crate) use sys::statvfs;
pub use sys::{SysDisk, SysPart, read_battery, read_health, read_sys};

/// Reads disks from `/sys/block` and `lsblk`.
pub struct LinuxBackend;

fn style_of(ls: Option<&LsDisk>) -> TableStyle {
    match ls.and_then(|disk| disk.pttype.as_deref()) {
        Some("gpt") => TableStyle::Gpt,
        Some("dos" | "mbr") => TableStyle::Mbr,
        _ => TableStyle::Raw,
    }
}

fn unique_of(style: TableStyle, ls: Option<&LsDisk>, sys: &SysDisk) -> String {
    let ptuuid = ls.and_then(|disk| disk.ptuuid.clone());
    match (style, ptuuid) {
        (TableStyle::Gpt, Some(guid)) => guid,
        (TableStyle::Mbr, Some(signature)) => format!("mbr:{}", signature.trim_start_matches("0x")),
        _ => format!(
            "raw:{}",
            sys.serial.clone().unwrap_or_else(|| sys.name.clone())
        ),
    }
}

fn volume_of(
    path: &str,
    fs: &LsFs,
    kind: PartKind,
    usage: &dyn Fn(&Path) -> Option<(u64, u64)>,
) -> Option<Volume> {
    let fstype = fs.fstype.as_deref()?;
    let (total, free) = fs.mounts.first().and_then(|m| usage(m)).unwrap_or((0, 0));
    Some(Volume {
        id: VolumeId(path.to_owned()),
        letters: Vec::new(),
        mount_points: fs.mounts.clone(),
        label: fs.label.clone(),
        fs: lsblk::fs_kind(fstype),
        fs_name: fstype.to_owned(),
        cluster: 0,
        total,
        free,
        flags: VolFlags {
            system: kind == PartKind::Efi,
            ..VolFlags::default()
        },
        bitlocker: BitLocker::Unknown,
    })
}

fn partitions_of(
    sys: &SysDisk,
    ls: Option<&LsDisk>,
    style: TableStyle,
    usage: &dyn Fn(&Path) -> Option<(u64, u64)>,
) -> Vec<Partition> {
    let mut out: Vec<Partition> = sys
        .parts
        .iter()
        .map(|part| {
            let info = ls.and_then(|disk| disk.parts.iter().find(|p| p.name == part.name));
            let (kind, type_id) = info
                .and_then(|p| p.parttype.as_deref())
                .map_or((PartKind::Unknown, String::new()), lsblk::kind_of);
            let path = format!("/dev/{}", part.name);
            Partition {
                number: part.number,
                extent: Extent::new(part.offset, part.size),
                kind,
                type_id,
                guid: info
                    .filter(|_| style == TableStyle::Gpt)
                    .and_then(|p| p.partuuid.clone()),
                name: info.map(|p| p.partlabel.clone()).unwrap_or_default(),
                attributes: 0,
                volume: info.and_then(|p| volume_of(&path, &p.fs, kind, usage)),
            }
        })
        .collect();
    if let (true, Some(disk)) = (out.is_empty(), ls)
        && let Some(volume) = volume_of(
            &format!("/dev/{}", sys.name),
            &disk.fs,
            PartKind::Basic,
            usage,
        )
    {
        out.push(Partition {
            number: 1,
            extent: Extent::new(0, sys.size),
            kind: PartKind::Basic,
            type_id: String::new(),
            guid: None,
            name: String::new(),
            attributes: 0,
            volume: Some(volume),
        });
    }
    out
}

/// The volume with the longest mount point that holds `path`.
fn owner_of(path: &Path, mounts: &[(PathBuf, VolumeId)]) -> Option<VolumeId> {
    mounts
        .iter()
        .filter(|(mount, _)| path.starts_with(mount))
        .max_by_key(|(mount, _)| mount.components().count())
        .map(|(_, id)| id.clone())
}

/// What the host adds to a snapshot besides the disks.
#[derive(Default)]
pub struct Env<'a> {
    /// The user's home folder.
    pub home: Option<&'a Path>,
    /// This program's executable.
    pub exe: Option<&'a Path>,
    /// Battery state.
    pub battery: Option<Battery>,
    /// Non-fatal read problems.
    pub notes: Vec<String>,
}

/// Join sysfs, `lsblk` and `statvfs` answers into a snapshot.
#[must_use]
pub fn build(
    sys: &[SysDisk],
    ls: &[LsDisk],
    usage: &dyn Fn(&Path) -> Option<(u64, u64)>,
    env: Env<'_>,
) -> DiskSnapshot {
    let mut disks: Vec<Disk> = sys
        .iter()
        .enumerate()
        .map(|(index, sd)| {
            let info = ls.iter().find(|disk| disk.name == sd.name);
            let style = style_of(info);
            let partitions = partitions_of(sd, info, style, usage);
            let bus = lsblk::bus_of(info.and_then(|d| d.tran.as_deref()), &sd.name);
            Disk {
                id: DiskId {
                    number: index as u32,
                    unique: unique_of(style, info, sd),
                },
                model: sd.model.clone(),
                serial: sd.serial.clone(),
                firmware: sd.firmware.clone(),
                managed: (bus == crate::model::Bus::Raid).then_some(Managed::Raid),
                bus,
                media: match sd.rotational {
                    Some(true) => Media::Hdd,
                    Some(false) => Media::Ssd,
                    None => Media::Unknown,
                },
                size: sd.size,
                sector: sd.sector,
                physical_sector: None,
                style,
                removable: sd.removable,
                read_only: sd.read_only,
                offline: false,
                system_disk: false,
                trim: None,
                seek_penalty: sd.rotational,
                free: crate::win::layout::free_extents(sd.size, style, &partitions),
                partitions,
                error: None,
            }
        })
        .collect();
    let mounts: Vec<(PathBuf, VolumeId)> = disks
        .iter()
        .flat_map(|disk| &disk.partitions)
        .filter_map(|part| part.volume.as_ref())
        .flat_map(|vol| vol.mount_points.iter().map(|m| (m.clone(), vol.id.clone())))
        .collect();
    let host = HostFacts {
        boot_volume: owner_of(Path::new("/"), &mounts),
        app_volumes: env
            .exe
            .and_then(|path| owner_of(path, &mounts))
            .into_iter()
            .collect(),
        profile_volume: env.home.and_then(|path| owner_of(path, &mounts)),
        pagefile_volumes: Vec::new(),
        battery: env.battery,
        platform: Platform::Linux,
        volumes_incomplete: false,
    };
    for disk in &mut disks {
        for volume in disk.partitions.iter_mut().filter_map(|p| p.volume.as_mut()) {
            volume.flags.boot = host.boot_volume.as_ref() == Some(&volume.id);
            volume.flags.app = host.app_volumes.contains(&volume.id);
            volume.flags.profile = host.profile_volume.as_ref() == Some(&volume.id);
            volume.flags.read_only = disk.read_only;
        }
        disk.system_disk = disk
            .partitions
            .iter()
            .any(|p| p.kind == PartKind::Efi || p.volume.as_ref().is_some_and(|v| v.flags.boot));
    }
    DiskSnapshot {
        disks,
        host,
        taken_ms: crate::win::read::now_ms(),
        elevated: is_root(),
        notes: env.notes,
    }
}

/// `lsblk -J` text, retrying with the old column name; `None` when `lsblk` is missing.
fn run_lsblk() -> Option<String> {
    for old in [false, true] {
        let output = std::process::Command::new("lsblk")
            .args(["-J", "-b", "-o", &lsblk::columns(old)])
            .output()
            .ok()?;
        if output.status.success() {
            return Some(String::from_utf8_lossy(&output.stdout).into_owned());
        }
    }
    None
}

impl DiskBackend for LinuxBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        let sys = read_sys(Path::new("/sys/block"));
        if sys.is_empty() {
            return Err(DiskError::Unsupported(
                "no block devices are listed in /sys/block",
            ));
        }
        let mut notes = Vec::new();
        let ls = match run_lsblk().map(|text| lsblk::parse(&text)) {
            Some(Ok(ls)) => ls,
            Some(Err(error)) => {
                notes.push(error.to_string());
                Vec::new()
            }
            None => {
                notes.push("lsblk is not available; file systems are not shown.".to_owned());
                Vec::new()
            }
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let exe = std::env::current_exe().ok();
        let env = Env {
            home: home.as_deref(),
            exe: exe.as_deref(),
            battery: read_battery(Path::new("/sys/class/power_supply")),
            notes,
        };
        Ok(build(&sys, &ls, &statvfs, env))
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        read_health(Path::new("/sys/block"), disk)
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
