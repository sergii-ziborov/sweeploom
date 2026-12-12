//! Parser and assembly tests of the Windows backend. They run on every OS: nothing here
//! opens a disk. The `.bin` fixtures are raw replies captured read-only (access 0) from a real
//! machine; the serial number inside `device_nvme.bin` was scrubbed.

use crate::DiskError;
use crate::model::{Bus, Extent, ForeignFs, Media, PartKind, Partition, TableStyle};
use crate::model_volume::FsKind;
use crate::win::device::{self, parse_descriptor};
use crate::win::layout::{self, free_extents, parse_layout};
use crate::win::volumes::{self, parse_disk_extents};

const GPT_4: &[u8] = include_bytes!("fixtures/layout_gpt_4.bin");
const DEVICE: &[u8] = include_bytes!("fixtures/device_nvme.bin");
const GEOMETRY: &[u8] = include_bytes!("fixtures/geometry.bin");
const ALIGNMENT: &[u8] = include_bytes!("fixtures/alignment.bin");
const SEEK: &[u8] = include_bytes!("fixtures/seek_penalty.bin");
const TRIM: &[u8] = include_bytes!("fixtures/trim.bin");
const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    bytes[at..at + data.len()].copy_from_slice(data);
}

/// A hand-built MBR `DRIVE_LAYOUT_INFORMATION_EX`: `(type, offset, length, number)` entries.
fn mbr_layout(signature: u32, entries: &[(u8, u64, u64, u32)]) -> Vec<u8> {
    let slots = entries.len().div_ceil(4) * 4;
    let mut bytes = vec![0_u8; 48 + slots * 144];
    put(&mut bytes, 4, &(slots as u32).to_le_bytes());
    put(&mut bytes, 8, &signature.to_le_bytes());
    for (index, (kind, offset, length, number)) in entries.iter().enumerate() {
        let at = 48 + index * 144;
        put(&mut bytes, at + 8, &offset.to_le_bytes());
        put(&mut bytes, at + 16, &length.to_le_bytes());
        put(&mut bytes, at + 24, &number.to_le_bytes());
        bytes[at + 32] = *kind;
    }
    bytes
}

fn mbr_parts(spans: &[(u64, u64)]) -> Vec<Partition> {
    let entries: Vec<_> = spans
        .iter()
        .enumerate()
        .map(|(i, (offset, size))| (0x07, *offset, *size, i as u32 + 1))
        .collect();
    parse_layout(&mbr_layout(1, &entries)).unwrap().partitions
}

#[test]
fn the_gpt_fixture_gives_this_machines_four_partitions() {
    let layout = parse_layout(GPT_4).unwrap();
    assert_eq!(layout.style, TableStyle::Gpt);
    let spans: Vec<_> = layout
        .partitions
        .iter()
        .map(|part| (part.extent.offset, part.extent.size, part.kind))
        .collect();
    assert_eq!(
        spans,
        [
            (17_408, 134_217_728, PartKind::Msr),
            (135_266_304, 209_715_200, PartKind::Efi),
            (344_981_504, 483_773_120_512, PartKind::Basic),
            (
                484_118_102_016,
                27_990_687_744,
                PartKind::Foreign(ForeignFs::Linux)
            ),
        ]
    );
    assert_eq!(
        layout.partitions[2].type_id,
        "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"
    );
    assert!(layout.partitions[2].guid.is_some());
    assert_eq!(layout.unique(), layout.gpt_guid);
    assert_eq!(layout.unique().unwrap().len(), 36);
    assert_eq!(layout.usable.unwrap().offset, 17_408);
}

#[test]
fn this_machines_tail_gap_of_one_mebibyte_is_not_shown() {
    let layout = parse_layout(GPT_4).unwrap();
    let (size, sector) = device::parse_geometry(GEOMETRY).unwrap();
    assert_eq!((size, sector), (512_110_190_592, 512));
    assert!(free_extents(size, TableStyle::Gpt, &layout.partitions).is_empty());
    assert!(layout::free_in(layout.usable.unwrap(), &layout.partitions).is_empty());
}

#[test]
fn an_mbr_layout_with_an_extended_partition_keeps_the_container() {
    let bytes = mbr_layout(
        0xdead_beef,
        &[
            (0x07, MIB, 100 * GIB, 1),
            (0x05, 101 * GIB, 200 * GIB, 0),
            (0x07, 101 * GIB + MIB, 50 * GIB, 2),
        ],
    );
    let layout = parse_layout(&bytes).unwrap();
    assert_eq!(layout.style, TableStyle::Mbr);
    assert_eq!(layout.unique().as_deref(), Some("mbr:deadbeef"));
    let kinds: Vec<_> = layout.partitions.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [PartKind::Basic, PartKind::Extended, PartKind::Basic]
    );
    assert_eq!(layout.partitions[0].type_id, "mbr:0x07");
    let free = free_extents(500 * GIB, TableStyle::Mbr, &layout.partitions);
    assert_eq!(
        free,
        [
            Extent::new(101 * GIB - GIB + MIB, GIB - MIB),
            Extent::new(301 * GIB, 199 * GIB)
        ]
    );
}

#[test]
fn an_empty_gpt_layout_is_all_free_minus_the_reserved_ends() {
    let mut bytes = vec![0_u8; 48];
    bytes[..4].copy_from_slice(&1_u32.to_le_bytes());
    let layout = parse_layout(&bytes).unwrap();
    assert!(layout.partitions.is_empty());
    let size = 100 * GIB;
    let free = free_extents(size, TableStyle::Gpt, &[]);
    assert_eq!(free.len(), 1);
    assert_eq!(free[0].offset, MIB);
    assert_eq!(free[0].end(), (size - 33 * 512) / MIB * MIB);
    assert!(free_extents(size, TableStyle::Raw, &[]).is_empty());
    let mut raw = vec![0_u8; 48];
    raw[..4].copy_from_slice(&2_u32.to_le_bytes());
    assert_eq!(parse_layout(&raw).unwrap().style, TableStyle::Raw);
}

#[test]
fn free_gaps_are_aligned_and_small_ones_dropped() {
    // 10 MiB between the partitions is slack and dropped.
    let near = mbr_parts(&[(MIB, 5 * MIB), (16 * MIB, 5 * MIB)]);
    assert!(layout::free_in(Extent::new(MIB, 21 * MIB), &near).is_empty());
    // 23 MiB is kept; its start is rounded up to the next MiB.
    let wide = mbr_parts(&[(MIB, 5 * MIB + 512), (30 * MIB, 5 * MIB)]);
    let free = layout::free_in(Extent::new(MIB, 35 * MIB), &wide);
    assert_eq!(free, [Extent::new(7 * MIB, 23 * MIB)]);
}

#[test]
fn a_truncated_or_odd_layout_is_a_parse_error() {
    assert!(matches!(
        parse_layout(&GPT_4[..300]),
        Err(DiskError::Parse(_))
    ));
    assert!(parse_layout(&[1, 0, 0]).is_err());
    assert!(parse_layout(&9_u32.to_le_bytes().repeat(12)).is_err());
}

#[test]
fn the_device_fixture_names_model_firmware_serial_and_bus() {
    let descriptor = parse_descriptor(DEVICE).unwrap();
    assert_eq!(descriptor.product, "WD PC SN740 SDDQNQD-512G-1201");
    assert_eq!(descriptor.revision, "73122101");
    assert_eq!(descriptor.bus_code, 17);
    assert!(!descriptor.removable);
    let serial = descriptor.serial.clone().unwrap();
    assert!(serial.len() > 8 && serial.chars().all(|c| c == 'X'));
    assert_eq!(device::bus_of(descriptor.bus_code), Bus::Nvme);
    assert_eq!(
        device::model_of(&descriptor),
        "WD PC SN740 SDDQNQD-512G-1201"
    );
}

#[test]
fn bus_codes_and_model_text_follow_the_table() {
    assert_eq!(device::bus_of(11), Bus::Sata);
    assert_eq!(device::bus_of(3), Bus::Sata);
    assert_eq!(device::bus_of(7), Bus::Usb);
    assert_eq!(device::bus_of(15), Bus::Virtual);
    assert_eq!(device::bus_of(8), Bus::Raid);
    assert_eq!(device::bus_of(12), Bus::Sd);
    assert_eq!(device::bus_of(99), Bus::Other("bus 99".to_owned()));
    let mut descriptor = parse_descriptor(DEVICE).unwrap();
    descriptor.vendor = "ATA".to_owned();
    descriptor.product = "ST2000DM008-2FR1".to_owned();
    assert_eq!(device::model_of(&descriptor), "ST2000DM008-2FR1");
    descriptor.vendor = "Samsung".to_owned();
    descriptor.product = "Portable SSD T5".to_owned();
    assert_eq!(device::model_of(&descriptor), "Samsung Portable SSD T5");
}

#[test]
fn small_property_replies_parse() {
    assert!(
        !device::parse_flag(SEEK).unwrap(),
        "an SSD has no seek penalty"
    );
    assert!(device::parse_flag(TRIM).unwrap());
    let (logical, physical) = device::parse_alignment(ALIGNMENT).unwrap();
    assert_eq!(logical, 512);
    assert!(physical >= 512);
    assert_eq!(device::media_of(Some(true)), Media::Hdd);
    assert_eq!(device::media_of(Some(false)), Media::Ssd);
    assert_eq!(device::media_of(None), Media::Unknown);
    let mut number = vec![0_u8; 12];
    number[4] = 3;
    assert_eq!(device::parse_number(&number).unwrap(), 3);
    let mut attributes = vec![0_u8; 16];
    attributes[8] = 3;
    assert_eq!(device::parse_attributes(&attributes).unwrap(), (true, true));
    assert_eq!(device::path_of(2), r"\\.\PhysicalDrive2");
}

#[test]
fn volume_names_extents_and_file_systems_decode() {
    assert_eq!(volumes::fs_kind("NTFS"), FsKind::Ntfs);
    assert_eq!(volumes::fs_kind("exFAT"), FsKind::ExFat);
    assert_eq!(volumes::fs_kind("FAT32"), FsKind::Fat32);
    assert_eq!(volumes::fs_kind("FAT"), FsKind::Fat);
    assert_eq!(volumes::fs_kind("ReFS"), FsKind::Refs);
    assert_eq!(volumes::fs_kind("RAW"), FsKind::Raw);
    assert_eq!(volumes::fs_kind("UDF"), FsKind::Other);
    let id = volumes::normalize_id(r"\\?\VOLUME{AB12CD34-0000-4000-8000-0123456789AB}");
    assert_eq!(id.0, r"\\?\Volume{ab12cd34-0000-4000-8000-0123456789ab}\");
    assert!(volumes::is_volume_id(&id.0));
    assert!(!volumes::is_volume_id(r"\\?\Volume{short}\"));
    assert_eq!(
        volumes::open_path(&id),
        r"\\?\Volume{ab12cd34-0000-4000-8000-0123456789ab}"
    );
    assert_eq!(volumes::letter_of(r"c:\"), Some('C'));
    assert_eq!(volumes::letter_of(r"D:\mount\"), None);
    let mut bytes = vec![0_u8; 8 + 2 * 24];
    bytes[0] = 2;
    bytes[8] = 1;
    bytes[16..24].copy_from_slice(&4096_i64.to_le_bytes());
    bytes[24..32].copy_from_slice(&1000_i64.to_le_bytes());
    bytes[32] = 2;
    assert_eq!(
        parse_disk_extents(&bytes).unwrap(),
        [(1, 4096, 1000), (2, 0, 0)]
    );
}
