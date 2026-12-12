//! Linux backend tests: a sysfs tree built in a temp folder and `lsblk` JSON strings. They run
//! on every OS and never read the real `/sys`.

use std::path::{Path, PathBuf};

use super::lsblk;
use super::{Env, build, read_battery, read_health, read_sys};
use crate::model::{Bus, DiskId, ForeignFs, Media, PartKind, TableStyle};
use crate::model_more::HealthStatus;
use crate::model_volume::FsKind;

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos());
        let root = std::env::temp_dir().join(format!("sl-sysfs-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn put(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn disk(&self, name: &str, sectors: u64, rotational: u8, model: &str) {
        self.put(&format!("block/{name}/size"), &format!("{sectors}\n"));
        self.put(
            &format!("block/{name}/queue/rotational"),
            &format!("{rotational}\n"),
        );
        self.put(&format!("block/{name}/queue/logical_block_size"), "512\n");
        self.put(&format!("block/{name}/removable"), "0\n");
        self.put(&format!("block/{name}/ro"), "0\n");
        self.put(
            &format!("block/{name}/device/model"),
            &format!("{model}  \n"),
        );
    }

    fn part(&self, disk: &str, name: &str, number: u32, start: u64, sectors: u64) {
        let dir = format!("block/{disk}/{name}");
        self.put(&format!("{dir}/partition"), &format!("{number}\n"));
        self.put(&format!("{dir}/start"), &format!("{start}\n"));
        self.put(&format!("{dir}/size"), &format!("{sectors}\n"));
    }

    fn block(&self) -> PathBuf {
        self.0.join("block")
    }

    /// A machine: a SATA HDD with an NTFS partition, an NVMe SSD with EFI and ext4 root.
    fn machine(&self) -> &Self {
        self.disk("sda", 3_907_029_168, 1, "ST2000DM008-2FR1");
        self.put("block/sda/device/serial", "WCC123\n");
        self.put("block/sda/device/firmware_rev", "0001\n");
        self.part("sda", "sda1", 1, 2048, 2_000_000_000);
        self.disk("nvme0n1", 1_000_215_216, 0, "Samsung SSD 970");
        self.part("nvme0n1", "nvme0n1p1", 1, 2048, 1_048_576);
        self.part("nvme0n1", "nvme0n1p2", 2, 1_050_624, 998_000_000);
        for skipped in ["loop0", "ram0", "zram0", "sr0", "fd0", "dm-0"] {
            self.disk(skipped, 100, 0, "x");
        }
        self
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LSBLK: &str = r#"{"blockdevices": [
 {"name":"nvme0n1","path":"/dev/nvme0n1","tran":"nvme","pttype":"gpt","ptuuid":"7C5D0E2A-1111-2222-3333-444455556666",
  "parttype":null,"fstype":null,"label":null,"mountpoints":[null],"children":[
   {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b","partlabel":"EFI","partuuid":"AAAA0001-0000-0000-0000-000000000001","fstype":"vfat","label":"ESP","mountpoints":["/boot/efi"]},
   {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","partlabel":null,"partuuid":"AAAA0001-0000-0000-0000-000000000002","fstype":"ext4","label":"root","mountpoints":["/","/var/snap"],
    "children":[{"name":"cryptroot","path":"/dev/mapper/cryptroot","fstype":"ext4","mountpoints":[null]}]}]},
 {"name":"sda","path":"/dev/sda","tran":"sata","pttype":"dos","ptuuid":"6a8f1c2b","mountpoint":null,"children":[
   {"name":"sda1","path":"/dev/sda1","parttype":"0x07","partlabel":null,"partuuid":"6a8f1c2b-01","fstype":"ntfs","label":"Data","mountpoint":"/mnt/data"}]}
]}"#;

fn usage(path: &Path) -> Option<(u64, u64)> {
    (path == Path::new("/mnt/data")).then_some((1000, 400))
}

#[test]
fn sysfs_lists_real_disks_sorted_and_skips_virtual_ones() {
    let tree = Tree::new();
    let disks = read_sys(&tree.machine().block());
    let names: Vec<_> = disks.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["nvme0n1", "sda"]);
    let sda = &disks[1];
    assert_eq!(sda.size, 3_907_029_168 * 512);
    assert_eq!(sda.rotational, Some(true));
    assert_eq!(sda.model, "ST2000DM008-2FR1");
    assert_eq!(
        (sda.serial.as_deref(), sda.firmware.as_deref()),
        (Some("WCC123"), Some("0001"))
    );
    assert_eq!(sda.parts.len(), 1);
    assert_eq!(
        (sda.parts[0].offset, sda.parts[0].size),
        (2048 * 512, 2_000_000_000 * 512)
    );
    assert_eq!(
        disks[0].parts.iter().map(|p| p.number).collect::<Vec<_>>(),
        [1, 2]
    );
}

#[test]
fn lsblk_json_parses_both_mount_point_spellings_and_drops_mappers() {
    let disks = lsblk::parse(LSBLK).unwrap();
    assert_eq!(disks.len(), 2);
    assert_eq!(
        disks[0].ptuuid.as_deref(),
        Some("7c5d0e2a-1111-2222-3333-444455556666")
    );
    assert_eq!(disks[0].parts.len(), 2, "the crypt child has no parttype");
    assert_eq!(
        disks[0].parts[1].fs.mounts,
        [PathBuf::from("/"), PathBuf::from("/var/snap")]
    );
    assert_eq!(disks[1].parts[0].fs.mounts, [PathBuf::from("/mnt/data")]);
    assert_eq!(disks[0].parts[0].partlabel, "EFI");
    assert!(lsblk::parse("not json").is_err());
    assert!(lsblk::parse("{}").is_err());
    assert!(lsblk::columns(false).ends_with("MOUNTPOINTS"));
    assert!(lsblk::columns(true).ends_with("MOUNTPOINT"));
}

#[test]
fn kinds_buses_and_file_systems_map() {
    assert_eq!(
        lsblk::kind_of("0x83"),
        (PartKind::Foreign(ForeignFs::Linux), "mbr:0x83".to_owned())
    );
    assert_eq!(lsblk::kind_of("0x07").0, PartKind::Basic);
    assert_eq!(
        lsblk::kind_of("C12A7328-F81F-11D2-BA4B-00A0C93EC93B").0,
        PartKind::Efi
    );
    assert_eq!(lsblk::bus_of(Some("sata"), "sda"), Bus::Sata);
    assert_eq!(lsblk::bus_of(None, "nvme1n1"), Bus::Nvme);
    assert_eq!(lsblk::bus_of(Some("usb"), "sdb"), Bus::Usb);
    assert_eq!(lsblk::bus_of(None, "mmcblk0"), Bus::Sd);
    assert_eq!(lsblk::bus_of(None, "vda"), Bus::Virtual);
    assert_eq!(lsblk::fs_kind("vfat"), FsKind::Fat32);
    assert_eq!(lsblk::fs_kind("ntfs3"), FsKind::Ntfs);
    assert_eq!(lsblk::fs_kind("exfat"), FsKind::ExFat);
    assert_eq!(lsblk::fs_kind("ext4"), FsKind::Other);
}

#[test]
fn the_snapshot_joins_sysfs_and_lsblk() {
    let tree = Tree::new();
    let sys = read_sys(&tree.machine().block());
    let ls = lsblk::parse(LSBLK).unwrap();
    let home = PathBuf::from("/home/me");
    let env = Env {
        home: Some(&home),
        notes: vec!["note".to_owned()],
        ..Env::default()
    };
    let snapshot = build(&sys, &ls, &usage, env);
    assert_eq!(snapshot.disks.len(), 2);
    let nvme = &snapshot.disks[0];
    assert_eq!(
        (nvme.bus.clone(), nvme.media, nvme.style),
        (Bus::Nvme, Media::Ssd, TableStyle::Gpt)
    );
    assert_eq!(nvme.id.unique, "7c5d0e2a-1111-2222-3333-444455556666");
    assert_eq!(nvme.partitions[0].kind, PartKind::Efi);
    assert!(nvme.partitions[0].guid.is_some());
    let root = nvme.partitions[1].volume.as_ref().unwrap();
    assert!(root.flags.boot && root.flags.profile, "/home falls under /");
    assert_eq!(root.label, "root");
    assert!(nvme.system_disk);
    let sda = &snapshot.disks[1];
    assert_eq!((sda.style, sda.media), (TableStyle::Mbr, Media::Hdd));
    assert_eq!(sda.id.unique, "mbr:6a8f1c2b");
    let data = sda.partitions[0].volume.as_ref().unwrap();
    assert_eq!((data.fs, data.total, data.free), (FsKind::Ntfs, 1000, 400));
    assert!(!data.flags.boot && !sda.system_disk);
    assert!(
        !sda.free.is_empty(),
        "the rest of the 2 TB disk is unallocated"
    );
    assert_eq!(snapshot.notes, ["note"]);
    assert_eq!(snapshot.host.platform, crate::model_volume::Platform::Linux);
}

#[test]
fn without_lsblk_the_disks_still_show_with_a_raw_table() {
    let tree = Tree::new();
    let sys = read_sys(&tree.machine().block());
    let snapshot = build(&sys, &[], &|_| None, Env::default());
    assert_eq!(snapshot.disks[1].style, TableStyle::Raw);
    assert_eq!(snapshot.disks[1].id.unique, "raw:WCC123");
    assert_eq!(snapshot.disks[1].partitions.len(), 1);
    assert!(snapshot.disks[1].partitions[0].volume.is_none());
}

#[test]
fn a_disk_with_a_file_system_and_no_table_gets_one_whole_disk_partition() {
    let tree = Tree::new();
    tree.disk("sdb", 2_000_000, 0, "Stick");
    let sys = read_sys(&tree.block());
    let json = r#"{"blockdevices":[{"name":"sdb","tran":"usb","fstype":"exfat","label":"STICK","mountpoints":["/media/stick"]}]}"#;
    let ls = lsblk::parse(json).unwrap();
    let snapshot = build(&sys, &ls, &|_| Some((10, 5)), Env::default());
    let part = &snapshot.disks[0].partitions[0];
    assert_eq!((part.extent.offset, part.extent.size), (0, 2_000_000 * 512));
    let volume = part.volume.as_ref().unwrap();
    assert_eq!((volume.fs, volume.free), (FsKind::ExFat, 5));
    assert_eq!(snapshot.disks[0].bus, Bus::Usb);
}

#[test]
fn temperature_comes_from_hwmon_when_present() {
    let tree = Tree::new();
    tree.machine();
    tree.put("block/nvme0n1/device/hwmon3/temp1_input", "41850\n");
    tree.put("block/nvme0n1/device/hwmon3/temp1_max", "84850\n");
    let id = |number| DiskId {
        number,
        unique: String::new(),
    };
    let hot = read_health(&tree.block(), &id(0)).unwrap();
    assert_eq!(
        (hot.temperature_c, hot.temperature_warn_c),
        (Some(41), Some(84))
    );
    assert_eq!(hot.status, HealthStatus::Healthy);
    let none = read_health(&tree.block(), &id(1)).unwrap();
    assert_eq!(
        (none.temperature_c, none.status),
        (None, HealthStatus::Unknown)
    );
    assert!(read_health(&tree.block(), &id(7)).is_err());
}

#[test]
fn the_battery_reads_status_and_capacity() {
    let tree = Tree::new();
    tree.put("ps/BAT0/status", "Discharging\n");
    tree.put("ps/BAT0/capacity", "27\n");
    let battery = read_battery(&tree.0.join("ps")).unwrap();
    assert_eq!((battery.on_battery, battery.percent), (true, 27));
    assert!(read_battery(&tree.0.join("nothing")).is_none());
}
