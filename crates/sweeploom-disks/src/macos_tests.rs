//! macOS backend tests: `diskutil` JSON strings and fake `statfs` rows. They run on every OS
//! and spawn nothing.

use std::path::{Path, PathBuf};

use super::parse::{self, MacInfo};
use super::{FsRow, build_full, build_store, health_of};
use crate::model::{Bus, DiskId, ForeignFs, Media, PartKind, TableStyle};
use crate::model_more::HealthStatus;
use crate::model_volume::{FsKind, Platform};

const LIST: &str = r#"{"AllDisks":["disk0","disk0s1","disk0s2","disk0s3","disk3","disk4","disk4s1","disk5"],
"AllDisksAndPartitions":[
 {"Content":"GUID_partition_scheme","DeviceIdentifier":"disk0","OSInternal":false,"Size":500277792768,"Partitions":[
   {"Content":"Apple_APFS_ISC","DeviceIdentifier":"disk0s1","Size":524288000},
   {"Content":"Apple_APFS","DeviceIdentifier":"disk0s2","Size":494384795648},
   {"Content":"Apple_APFS_Recovery","DeviceIdentifier":"disk0s3","Size":5368709120}]},
 {"APFSPhysicalStores":[{"DeviceIdentifier":"disk0s2"}],"APFSVolumes":[
   {"DeviceIdentifier":"disk3s1","MountPoint":"/","VolumeName":"Macintosh HD","CapacityInUse":15000000000},
   {"DeviceIdentifier":"disk3s2","MountPoint":"/System/Volumes/Data","VolumeName":"Data","CapacityInUse":200000000000},
   {"DeviceIdentifier":"disk3s3","VolumeName":"Preboot","CapacityInUse":6000000000}],
  "Content":"Apple_APFS_Container","DeviceIdentifier":"disk3","Size":494384795648},
 {"Content":"FDisk_partition_scheme","DeviceIdentifier":"disk4","Size":32000000000,"Partitions":[
   {"Content":"Microsoft Basic Data","DeviceIdentifier":"disk4s1","MountPoint":"/Volumes/STICK","Size":31999000000,"VolumeName":"STICK"}]},
 {"Content":"GUID_partition_scheme","DeviceIdentifier":"disk5","Size":1000000000,"Partitions":[
   {"Content":"Apple_HFS","DeviceIdentifier":"disk5s1","Size":900000000,"VolumeName":"Image"}]}
]}"#;

fn info(id: &str) -> Option<MacInfo> {
    let json = match id {
        "disk0" => {
            r#"{"MediaName":"APPLE SSD AP0512Q","BusProtocol":"Apple Fabric","SolidState":true,"Removable":false,"SMARTStatus":"Verified","DeviceBlockSize":4096,"DiskUUID":"AAAA0000-1111-2222-3333-444455556666","VirtualOrPhysical":"Physical"}"#
        }
        "disk4" => {
            r#"{"MediaName":"USB DISK 3.0","BusProtocol":"USB","SolidState":false,"Removable":true,"DeviceBlockSize":512,"VirtualOrPhysical":"Physical"}"#
        }
        "disk4s1" => r#"{"FilesystemType":"exfat"}"#,
        "disk5" => {
            r#"{"MediaName":"Disk Image","BusProtocol":"Disk Image","VirtualOrPhysical":"Virtual"}"#
        }
        _ => return None,
    };
    parse::parse_info(json).ok()
}

fn usage(path: &Path) -> Option<(u64, u64)> {
    match path.to_str()? {
        "/" => Some((494_384_795_648, 300_000_000_000)),
        "/Volumes/STICK" => Some((31_000_000_000, 1_000_000_000)),
        _ => None,
    }
}

#[test]
fn the_list_groups_disks_partitions_and_containers() {
    let entries = parse::parse_list(LIST).unwrap();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].parts.len(), 3);
    assert_eq!(entries[1].stores, ["disk0s2"]);
    assert_eq!(entries[1].volumes.len(), 3);
    assert_eq!(
        entries[1].volumes[1].mount.as_deref(),
        Some(Path::new("/System/Volumes/Data"))
    );
    assert!(entries[1].volumes[2].mount.is_none());
    assert!(parse::parse_list("nope").is_err());
    assert!(parse::parse_list("{}").is_err());
}

#[test]
fn an_apfs_container_folds_into_its_physical_partition() {
    let entries = parse::parse_list(LIST).unwrap();
    let snapshot = build_full(&entries, &info, &usage);
    let names: Vec<_> = snapshot.disks.iter().map(|d| d.model.as_str()).collect();
    assert_eq!(
        names,
        ["APPLE SSD AP0512Q", "USB DISK 3.0"],
        "the container and the image are not disks"
    );
    let disk = &snapshot.disks[0];
    assert_eq!(
        (disk.id.number, disk.bus.clone(), disk.media),
        (0, Bus::Nvme, Media::Ssd)
    );
    assert_eq!((disk.style, disk.sector), (TableStyle::Gpt, 4096));
    assert_eq!(disk.id.unique, "aaaa0000-1111-2222-3333-444455556666");
    let kinds: Vec<_> = disk.partitions.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            PartKind::Recovery,
            PartKind::Foreign(ForeignFs::Apple),
            PartKind::Recovery
        ]
    );
    let apfs = disk.partitions[1].volume.as_ref().unwrap();
    assert_eq!(apfs.label, "Macintosh HD · Data · Preboot");
    assert_eq!(apfs.fs_name, "APFS");
    assert_eq!((apfs.total, apfs.free), (494_384_795_648, 300_000_000_000));
    assert!(apfs.flags.boot);
    assert_eq!(apfs.mount_points.len(), 2);
    assert!(disk.system_disk);
    assert!(disk.partitions[0].volume.is_none());
    assert_eq!(disk.partitions[0].extent.offset, 20 * 1024);
    assert_eq!(disk.partitions[1].extent.offset, 20 * 1024 + 524_288_000);
    assert_eq!(snapshot.host.boot_volume.as_ref(), Some(&apfs.id));
    assert_eq!(snapshot.host.platform, Platform::MacFull);
    assert_eq!(snapshot.notes.len(), 1);
}

#[test]
fn a_usb_stick_keeps_its_file_system_and_flags() {
    let snapshot = build_full(&parse::parse_list(LIST).unwrap(), &info, &usage);
    let stick = &snapshot.disks[1];
    assert_eq!(
        (stick.bus.clone(), stick.media, stick.removable),
        (Bus::Usb, Media::Hdd, true)
    );
    assert_eq!(stick.style, TableStyle::Mbr);
    assert_eq!(stick.seek_penalty, Some(true));
    let volume = stick.partitions[0].volume.as_ref().unwrap();
    assert_eq!(
        (volume.fs, volume.label.as_str(), volume.free),
        (FsKind::ExFat, "STICK", 1_000_000_000)
    );
    assert!(!volume.flags.boot && !stick.system_disk);
    assert_eq!(
        stick.id.unique, "raw:disk4",
        "no uuid, so the name stands in"
    );
}

#[test]
fn numbers_kinds_and_file_systems_map() {
    assert_eq!(parse::numbers_of("disk12"), Some((12, None)));
    assert_eq!(parse::numbers_of("disk12s3"), Some((12, Some(3))));
    assert_eq!(parse::numbers_of("loop0"), None);
    assert_eq!(parse::kind_of("EFI"), PartKind::Efi);
    assert_eq!(
        parse::kind_of("Linux Filesystem"),
        PartKind::Foreign(ForeignFs::Linux)
    );
    assert_eq!(parse::kind_of("Windows_NTFS"), PartKind::Basic);
    assert_eq!(parse::kind_of("???"), PartKind::Unknown);
    assert_eq!(parse::fs_kind("msdos"), FsKind::Fat32);
    assert_eq!(parse::fs_kind("hfs"), FsKind::Other);
}

#[test]
fn smart_status_decides_health() {
    let id = DiskId {
        number: 0,
        unique: "u".to_owned(),
    };
    let mut facts = info("disk0").unwrap();
    assert_eq!(health_of(&id, &facts).status, HealthStatus::Healthy);
    facts.smart = Some("Failing".to_owned());
    let failing = health_of(&id, &facts);
    assert_eq!(failing.status, HealthStatus::Failing);
    assert_eq!(failing.reasons.len(), 1);
    facts.smart = Some("Not Supported".to_owned());
    assert_eq!(health_of(&id, &facts).status, HealthStatus::Unknown);
}

#[test]
fn the_store_edition_shows_mounted_volumes_as_one_pseudo_disk() {
    let rows = [
        FsRow {
            mount: PathBuf::from("/"),
            device: "/dev/disk3s1s1".to_owned(),
            fstype: "apfs".to_owned(),
            total: 500,
            free: 300,
            read_only: false,
        },
        FsRow {
            mount: PathBuf::from("/Volumes/STICK"),
            device: "/dev/disk4s1".to_owned(),
            fstype: "msdos".to_owned(),
            total: 32,
            free: 20,
            read_only: true,
        },
    ];
    let snapshot = build_store(&rows);
    assert_eq!(snapshot.disks.len(), 1);
    let disk = &snapshot.disks[0];
    assert_eq!(
        (disk.model.as_str(), disk.size, disk.partitions.len()),
        ("Mounted volumes", 532, 2)
    );
    assert_eq!(disk.partitions[1].extent.offset, 500);
    let stick = disk.partitions[1].volume.as_ref().unwrap();
    assert_eq!(
        (stick.fs, stick.label.as_str(), stick.flags.read_only),
        (FsKind::Fat32, "STICK", true)
    );
    let root = disk.partitions[0].volume.as_ref().unwrap();
    assert!(root.flags.boot);
    assert_eq!(root.label, "Macintosh HD");
    assert_eq!(snapshot.host.platform, Platform::MacStore);
    assert!(build_store(&[]).disks[0].partitions.is_empty());
}
