//! Drive facts: the pure mappings and parsers, on every OS, plus read-only probes of the system
//! drive (no write, no admin).

use super::unix::{disk_of, linux_kind, longest, mac_external, parse_mountinfo, unescape};
use super::*;

#[test]
fn windows_drive_types_and_buses_map_to_kinds() {
    assert_eq!(kind_of(2, None), (DriveKind::Removable, None));
    assert_eq!(kind_of(2, Some(7)), (DriveKind::Removable, Some("usb")));
    assert_eq!(kind_of(3, Some(7)), (DriveKind::External, Some("usb")));
    assert_eq!(kind_of(3, Some(0xC)), (DriveKind::External, Some("sd")));
    assert_eq!(kind_of(3, Some(0xD)), (DriveKind::External, Some("mmc")));
    assert_eq!(
        kind_of(3, Some(0x11)),
        (DriveKind::Fixed, None),
        "NVMe stays fixed"
    );
    assert_eq!(kind_of(3, None), (DriveKind::Fixed, None));
    assert_eq!(kind_of(4, None), (DriveKind::Network, None));
    assert_eq!(kind_of(5, None), (DriveKind::Optical, None));
    assert_eq!(kind_of(6, None), (DriveKind::Ram, None));
    assert_eq!(kind_of(0, None), (DriveKind::Unknown, None));
    assert!(DriveKind::External.is_removable() && !DriveKind::Network.is_removable());
}

const MOUNTINFO: &str = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
36 22 0:32 / /proc rw - proc proc rw
90 22 8:17 / /media/demo/KINGSTON rw,nosuid shared:50 - vfat /dev/sdb1 rw
91 22 179:1 / /run/media/demo/SD\\040CARD rw - exfat /dev/mmcblk0p1 rw
92 22 0:50 / /mnt/share rw - cifs //server/share rw
";

#[test]
fn mountinfo_is_parsed_with_escapes_and_the_longest_prefix_wins() {
    let mounts = parse_mountinfo(MOUNTINFO);
    assert_eq!(mounts.len(), 5);
    assert_eq!(mounts[3].point, "/run/media/demo/SD CARD");
    assert_eq!(unescape(r"a\040b\\c"), r"a b\\c");
    let hit = longest(&mounts, "/media/demo/KINGSTON/run.sh").expect("a mount");
    assert_eq!(hit.source, "/dev/sdb1");
    assert_eq!(
        longest(&mounts, "/media/demo/KINGSTONX/a").map(|m| m.point.as_str()),
        Some("/")
    );
    assert_eq!(
        longest(&mounts, "/home/demo").map(|m| m.source.as_str()),
        Some("/dev/sda2")
    );
}

#[test]
fn partitions_map_to_their_disk_and_sysfs_to_a_kind() {
    assert_eq!(disk_of("/dev/sdb1").as_deref(), Some("sdb"));
    assert_eq!(disk_of("/dev/mmcblk0p1").as_deref(), Some("mmcblk0"));
    assert_eq!(disk_of("/dev/nvme0n1p2").as_deref(), Some("nvme0n1"));
    assert_eq!(disk_of("/dev/nvme0n1").as_deref(), Some("nvme0n1"));
    assert_eq!(disk_of("/dev/mapper/root"), None);
    assert_eq!(disk_of("proc"), None);
    let usb = "/sys/devices/pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host6/block/sdb";
    assert_eq!(linux_kind(Some("0\n"), Some(usb)), (true, Some("usb")));
    assert_eq!(
        linux_kind(Some("1\n"), Some("/sys/devices/x/block/sdc")),
        (true, None)
    );
    assert_eq!(
        linux_kind(Some("0\n"), Some("/sys/devices/pci/nvme/block/nvme0n1")),
        (false, None)
    );
}

#[test]
fn mac_volumes_outside_the_boot_disk_are_external() {
    assert!(mac_external(
        "/Volumes/Stick",
        "/dev/disk4s1",
        "/dev/disk3s1s1"
    ));
    assert!(!mac_external(
        "/Volumes/Data",
        "/dev/disk3s5",
        "/dev/disk3s1s1"
    ));
    assert!(!mac_external("/", "/dev/disk4s1", "/dev/disk3s1s1"));
}

#[cfg(windows)]
#[test]
fn the_system_drive_is_fixed_and_has_a_root() {
    let root = mount_root(std::path::Path::new(r"C:\Windows")).expect("a root");
    assert_eq!(root.to_string_lossy().to_ascii_lowercase(), r"c:\");
    let facts = classify(&root).expect("classified");
    assert!(matches!(facts.kind, DriveKind::Fixed | DriveKind::External));
    assert_ne!(present_mask() & (1 << 2), 0, "C: is present");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_root_file_system_is_classified() {
    let root = mount_root(std::path::Path::new("/")).expect("a root");
    assert!(classify(&root).is_ok());
}
