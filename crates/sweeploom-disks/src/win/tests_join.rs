//! Tests of how disks, volumes and host facts are joined into a snapshot. Pure, run on every
//! OS, never open a disk.

use crate::model::{Bus, Managed, Partition, TableStyle};
use crate::model_volume::{BitLocker, VolFlags};
use crate::win::layout::parse_layout;
use crate::win::read::{self, assemble, fill_layout};
use crate::win::volumes::Found;
use crate::{DiskError, fake_data};

const GPT_4: &[u8] = include_bytes!("fixtures/layout_gpt_4.bin");

fn strip_volumes(disks: &mut [crate::model::Disk]) -> Vec<Found> {
    let mut found = Vec::new();
    for disk in disks {
        for part in &mut disk.partitions {
            if let Some(mut volume) = part.volume.take() {
                volume.flags = VolFlags::default();
                found.push(Found {
                    volume,
                    extents: vec![(disk.id.number, part.extent.offset, part.extent.size)],
                });
            }
        }
    }
    found
}

#[test]
fn volumes_attach_to_the_partition_that_starts_where_they_do() {
    let mut disks = fake_data::disks();
    let found = strip_volumes(&mut disks);
    let host = fake_data::host();
    let snapshot = assemble(disks, found, host, &|v| v.flags.boot, false, Vec::new());
    let original = fake_data::disks();
    for (got, want) in snapshot.disks.iter().zip(&original) {
        for (a, b) in got.partitions.iter().zip(&want.partitions) {
            let key = |p: &Partition| {
                p.volume
                    .as_ref()
                    .map(|v| (v.id.clone(), v.letters.clone(), v.flags))
            };
            assert_eq!(key(a), key(b));
        }
        assert_eq!(got.system_disk, want.system_disk);
    }
    assert!(!snapshot.elevated);
}

#[test]
fn a_spanned_volume_marks_its_disks_dynamic_and_is_not_attached() {
    let mut disks = fake_data::disks();
    let mut found = strip_volumes(&mut disks);
    found[1].extents = vec![(0, 1, 1), (1, 1, 1)];
    let notes = vec!["n".to_owned()];
    let snapshot = assemble(disks, found, fake_data::host(), &|_| false, true, notes);
    assert_eq!(snapshot.disks[0].managed, Some(Managed::Dynamic));
    assert_eq!(snapshot.disks[1].managed, Some(Managed::Dynamic));
    assert!(snapshot.disks[0].partitions[2].volume.is_none());
    assert_eq!(snapshot.notes, ["n"]);
}

#[test]
fn bitlocker_values_land_on_the_lettered_volume() {
    let mut disks = fake_data::disks();
    let found = strip_volumes(&mut disks);
    let mut snapshot = assemble(
        disks,
        found,
        fake_data::host(),
        &|_| false,
        false,
        Vec::new(),
    );
    let values = [('C', BitLocker::On), ('Z', BitLocker::Locked)];
    read::apply_bitlocker(&mut snapshot, &values);
    let c = snapshot.disks[0].partitions[2].volume.as_ref().unwrap();
    assert_eq!(c.bitlocker, BitLocker::On);
    let d = snapshot.disks[1].partitions[1].volume.as_ref().unwrap();
    assert_eq!(
        d.bitlocker,
        BitLocker::Off,
        "D: has no value and stays as it was"
    );
    assert_eq!(read::letters(&snapshot), ['C', 'D', 'E']);
}

#[test]
fn an_unreadable_table_leaves_a_raw_disk_with_a_muted_error() {
    let mut disk = read::placeholder(3, &DiskError::NotFound);
    assert!(disk.error.is_some());
    disk.error = None;
    fill_layout(&mut disk, Err(DiskError::Denied { admin_helps: true }));
    assert_eq!(disk.style, TableStyle::Raw);
    assert!(disk.error.as_deref().unwrap().contains("Partition table"));
    assert_eq!(disk.id.unique, "raw:disk3");
    disk.error = None;
    fill_layout(&mut disk, Err(DiskError::Unsupported("x")));
    assert!(disk.error.is_none(), "a blank disk is not an error");
}

#[test]
fn raid_and_spaces_buses_make_a_managed_disk() {
    let mut disk = read::placeholder(0, &DiskError::NotFound);
    disk.bus = Bus::Raid;
    fill_layout(&mut disk, parse_layout(GPT_4));
    assert_eq!(disk.managed, Some(Managed::Raid));
    disk.managed = None;
    disk.bus = Bus::Other("Storage Spaces".to_owned());
    fill_layout(&mut disk, parse_layout(GPT_4));
    assert_eq!(disk.managed, Some(Managed::StorageSpaces));
}
