//! Bounds of Shrink and Extend: estimates, exact limits, the boot volume extra and battery.

use super::*;
use crate::fake_data::{GIB, MIB, disk0, disk1, host};
use crate::model::DiskId;
use crate::model_more::Analysis;
use crate::model_volume::Battery;
use crate::safety_rules::Cell;

#[test]
fn estimate_bounds_and_the_boot_volume_extra() {
    let h = host();
    let disk = disk1();
    let e = &disk.partitions[2];
    // E: 312 GiB used: min = used + 31.2 GiB, rounded up to 344 GiB; the gap follows E:.
    let (min, max, exact) = bounds(OpClass::Shrink, &disk, e, &h, None).unwrap();
    assert_eq!((min, max, exact), (344 * GIB, e.extent.size, false));
    let (_, max, _) = bounds(OpClass::Extend, &disk, e, &h, None).unwrap();
    assert_eq!(max, e.extent.size + disk.free[0].size);
    let d = &disk.partitions[1];
    let refusal = bounds(OpClass::Extend, &disk, d, &h, None).unwrap_err();
    assert_eq!(refusal.rule, Rule::NoAdjacentFree);
    assert_eq!(boot_min(100 * GIB), 120 * GIB, "20 GiB floor");
    assert_eq!(boot_min(612 * GIB), 680 * GIB, "10 % of the new size");
    let c_disk = disk0();
    let c = &c_disk.partitions[2];
    let (min, _, _) = bounds(OpClass::Shrink, &c_disk, c, &h, None).unwrap();
    assert_eq!(min, 680 * GIB);
    let refusal = bounds(OpClass::Extend, &c_disk, c, &h, None).unwrap_err();
    assert!(refusal.text.contains("Recovery partition sits there"));
}

#[test]
fn exact_bounds_come_from_analyze_for_the_same_extent() {
    let h = host();
    let disk = disk1();
    let e = &disk.partitions[2];
    let analysis = Analysis {
        disk: DiskId {
            number: 1,
            unique: disk.id.unique.clone(),
        },
        fingerprint: String::new(),
        bitmaps: Vec::new(),
        nvme: None,
        counters: None,
        bitlocker: Vec::new(),
        dirty: Vec::new(),
        supported: vec![(e.extent, 300 * GIB, e.extent.size + 10 * GIB)],
    };
    let allow = allowed(
        OpClass::Shrink,
        &Spot::Partition(&disk, e),
        &h,
        Some(&analysis),
    );
    assert_eq!(
        allow,
        Allow::Bounded {
            min: 313 * GIB,
            max: e.extent.size,
            exact: true
        }
    );
    let (_, max, exact) = bounds(OpClass::Extend, &disk, e, &h, Some(&analysis)).unwrap();
    assert_eq!((max, exact), (e.extent.size + 10 * GIB, true));
}

#[test]
fn low_battery_blocks_resizes_and_the_checks_say_plugged_in_otherwise() {
    let mut h = host();
    let disk = disk1();
    let spot = Spot::Partition(&disk, &disk.partitions[2]);
    let ok = checks(OpClass::Delete, &spot, &h);
    assert!(ok.iter().any(|c| c.ok && c.text == "Plugged in"));
    assert!(
        ok.iter()
            .any(|c| c.ok && c.text == "Not the Windows volume")
    );
    h.battery = Some(Battery {
        on_battery: true,
        percent: 12,
    });
    assert_eq!(
        combined(OpClass::Shrink, &spot, &h),
        Cell::No(Rule::OnBattery)
    );
    assert_eq!(combined(OpClass::Delete, &spot, &h), Cell::Typed);
    assert_eq!(gap_after(&disk, &disk.partitions[2]), Some(disk.free[0]));
    assert!(disk.free[0].offset.is_multiple_of(MIB));
}

#[test]
fn missing_volume_data_and_oem_partitions_never_turn_into_permission() {
    let mut h = host();
    let mut disk = disk1();
    disk.partitions[2].volume = None;
    let spot = Spot::Partition(&disk, &disk.partitions[2]);
    assert_eq!(combined(OpClass::Delete, &spot, &h), Cell::Typed);
    h.volumes_incomplete = true;
    assert_eq!(
        combined(OpClass::Delete, &spot, &h),
        Cell::No(Rule::Unsupported)
    );
    assert_eq!(combined(OpClass::Analyze, &spot, &h), Cell::Yes);
    let mut disk = disk1();
    disk.partitions[2].attributes = 0x8000_0000_0000_0001;
    let spot = Spot::Partition(&disk, &disk.partitions[2]);
    assert_eq!(
        combined(OpClass::Delete, &spot, &host()),
        Cell::No(Rule::Recovery)
    );
    for byte in [0x12, 0x17, 0x84, 0xde] {
        assert_eq!(
            crate::kinds::kind_of_mbr(byte),
            crate::model::PartKind::Recovery
        );
    }
}

#[test]
fn a_disk_is_found_by_number_and_identity_together() {
    let one = disk1();
    let mut twin = disk1();
    twin.id.number = 3;
    let id = |number| DiskId {
        number,
        unique: one.id.unique.clone(),
    };
    let both = [one.clone(), twin.clone()];
    assert!(
        crate::plan::find_disk(&both, &id(1)).is_none(),
        "a shared identity is refused"
    );
    assert!(crate::plan::find_disk(std::slice::from_ref(&twin), &id(1)).is_none());
    assert_eq!(crate::plan::find_disk(&[one.clone(), twin], &id(9)), None);
    assert_eq!(
        crate::plan::find_disk(std::slice::from_ref(&one), &id(1)),
        Some(&one)
    );
}
