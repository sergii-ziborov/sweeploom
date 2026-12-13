//! The fake machine: two disks, their health and a fake Analyze result.
//!
//! Disk 0 is an NVMe SSD with the Windows volume. Disk 1 is a SATA hard drive with two
//! data volumes and 263 GiB unallocated. Everything is deterministic.

use crate::fake_build::{disk_base, part, vol, volume_id};
use crate::fake_ops::gaps;
use crate::kinds::guid;
use crate::model::{Bus, Disk, Media, PartKind};
use crate::model_volume::{FsKind, HostFacts, Platform, VolFlags, VolumeId};

pub use crate::fake_health::{analysis, health};

/// One mebibyte.
pub const MIB: u64 = 1 << 20;
/// One gibibyte.
pub const GIB: u64 = 1 << 30;
/// Unix milliseconds of the fake "now": 2026-12-10 12:00 UTC.
pub const NOW_MS: u64 = 1_796_904_000_000;

/// Volume id of the Windows volume.
#[must_use]
pub fn c_id() -> VolumeId {
    volume_id(3)
}

/// Volume id of the data volume D:.
#[must_use]
pub fn d_id() -> VolumeId {
    volume_id(5)
}

/// Volume id of the backup volume E:.
#[must_use]
pub fn e_id() -> VolumeId {
    volume_id(6)
}

/// Disk 0: NVMe SSD with EFI, MSR, C: and Recovery. No unallocated sliver is left.
#[must_use]
pub fn disk0() -> Disk {
    let size = 1_000_204_886_016;
    let mut disk = disk_base(
        0,
        "3f1a9d52-8c6e-4b0a-9f3e-5a7d2c1b0e41",
        "Samsung SSD 990 PRO 1TB",
        Bus::Nvme,
        Media::Ssd,
        size,
    );
    disk.system_disk = true;
    let efi_flags = VolFlags {
        system: true,
        ..VolFlags::default()
    };
    let win_flags = VolFlags {
        boot: true,
        pagefile: true,
        hibernation: true,
        app: true,
        profile: true,
        ..VolFlags::default()
    };
    let (efi, msr, recovery) = (260 * MIB, 16 * MIB, 750 * MIB);
    let c_offset = MIB + efi + msr;
    let c_size = size - MIB - recovery - c_offset;
    let recovery_at = c_offset + c_size;
    disk.partitions = vec![
        part(
            1,
            MIB,
            efi,
            PartKind::Efi,
            guid::EFI,
            "EFI system partition",
            Some(vol(
                volume_id(1),
                None,
                "",
                FsKind::Fat32,
                "FAT32",
                512,
                (efi - 4 * MIB, 56 * MIB),
                efi_flags,
            )),
        ),
        part(
            2,
            MIB + efi,
            msr,
            PartKind::Msr,
            guid::MSR,
            "Microsoft reserved partition",
            None,
        ),
        part(
            3,
            c_offset,
            c_size,
            PartKind::Basic,
            guid::BASIC_DATA,
            "Basic data partition",
            Some(vol(
                c_id(),
                Some('C'),
                "Windows",
                FsKind::Ntfs,
                "NTFS",
                4096,
                (c_size, 612 * GIB),
                win_flags,
            )),
        ),
        part(
            4,
            recovery_at,
            recovery,
            PartKind::Recovery,
            guid::RECOVERY,
            "Basic data partition",
            Some(vol(
                volume_id(4),
                None,
                "Recovery",
                FsKind::Ntfs,
                "NTFS",
                4096,
                (recovery - MIB, 470 * MIB),
                VolFlags::default(),
            )),
        ),
    ];
    disk.free = gaps(&disk);
    disk
}

/// Disk 1: SATA HDD with MSR, D:, E: and 263 GiB unallocated.
#[must_use]
pub fn disk1() -> Disk {
    let size = 2_000_398_934_016;
    let mut disk = disk_base(
        1,
        "9be1c4a7-2d3f-4e58-b6a0-71c8f2d9e305",
        "ST2000DM008 BarraCuda 2TB",
        Bus::Sata,
        Media::Hdd,
        size,
    );
    let d_size = 1200 * GIB;
    let e_size = 400 * GIB;
    let d_at = 17 * MIB;
    let e_at = d_at + d_size;
    disk.partitions = vec![
        part(
            1,
            MIB,
            16 * MIB,
            PartKind::Msr,
            guid::MSR,
            "Microsoft reserved partition",
            None,
        ),
        part(
            2,
            d_at,
            d_size,
            PartKind::Basic,
            guid::BASIC_DATA,
            "Basic data partition",
            Some(vol(
                d_id(),
                Some('D'),
                "Data",
                FsKind::Ntfs,
                "NTFS",
                4096,
                (d_size, 840 * GIB),
                VolFlags::default(),
            )),
        ),
        part(
            3,
            e_at,
            e_size,
            PartKind::Basic,
            guid::BASIC_DATA,
            "Basic data partition",
            Some(vol(
                e_id(),
                Some('E'),
                "Old backup",
                FsKind::Ntfs,
                "NTFS",
                4096,
                (e_size, 312 * GIB),
                VolFlags::default(),
            )),
        ),
    ];
    disk.free = gaps(&disk);
    disk
}

/// Both disks.
#[must_use]
pub fn disks() -> Vec<Disk> {
    vec![disk0(), disk1()]
}

/// Host facts of the fake machine: Windows, C: holds everything, no battery.
#[must_use]
pub fn host() -> HostFacts {
    HostFacts {
        boot_volume: Some(c_id()),
        app_volumes: vec![c_id()],
        profile_volume: Some(c_id()),
        pagefile_volumes: vec![c_id()],
        battery: None,
        platform: Platform::Windows,
        volumes_incomplete: false,
    }
}
