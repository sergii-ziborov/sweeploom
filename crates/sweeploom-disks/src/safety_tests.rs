//! The full table of section 7.1, precedence, file system rows and bounds.

use super::*;
use crate::fake_data::{disk0, disk1, e_id, host};
use crate::kinds::guid;
use crate::model::{ForeignFs, Managed, Media};
use crate::model_volume::{BitLocker, FsKind, VolFlags};
use crate::safety_rules::COLUMNS;

/// Cells from a code: Y yes, R at restart, B bounded, T typed, - not applicable, x refused.
fn expect(code: &str, rule: Rule) -> Vec<Cell> {
    code.split_whitespace()
        .map(|token| match token {
            "Y" => Cell::Yes,
            "R" => Cell::AtRestart,
            "B" => Cell::Bounded,
            "T" => Cell::Typed,
            "-" => Cell::Na,
            "x" => Cell::No(rule),
            other => panic!("bad code {other}"),
        })
        .collect()
}

fn row_of(spot: &Spot<'_>, host: &HostFacts) -> Vec<Cell> {
    COLUMNS.iter().map(|op| combined(*op, spot, host)).collect()
}

fn part_row(disk: &Disk, index: usize, host: &HostFacts) -> Vec<Cell> {
    row_of(&Spot::Partition(disk, &disk.partitions[index]), host)
}

/// Disk 1 with E: changed by `edit`.
fn e_with(edit: impl FnOnce(&mut Partition)) -> Disk {
    let mut disk = disk1();
    edit(&mut disk.partitions[2]);
    disk
}

fn flags(edit: impl FnOnce(&mut VolFlags)) -> Disk {
    e_with(|part| edit(&mut part.volume.as_mut().unwrap().flags))
}

//                         Check Repair Optimize Format Delete New Shrink Extend Letter Label
/// An edit of a test object and the rule it should trigger.
type Edit<T> = (fn(&mut T), Rule);

const KIND: &str = "x x x x x - x x x x";
const HOST: &str = "Y R Y x x - B B x Y";
const DATA: &str = "Y Y Y T T - B B Y Y";
const ALL: &str = "x x x x x x x x x x";

#[test]
fn efi_msr_and_recovery_refuse_everything() {
    let disk = disk0();
    let h = host();
    assert_eq!(part_row(&disk, 0, &h), expect(KIND, Rule::Efi));
    assert_eq!(part_row(&disk, 1, &h), expect(KIND, Rule::Msr));
    assert_eq!(part_row(&disk, 3, &h), expect(KIND, Rule::Recovery));
}

#[test]
fn host_volumes_allow_checks_and_bounded_resizes_only() {
    let h = host();
    let cases: [Edit<VolFlags>; 4] = [
        (|f| f.boot = true, Rule::Boot),
        (|f| f.app = true, Rule::App),
        (|f| f.profile = true, Rule::Profile),
        (|f| f.pagefile = true, Rule::Pagefile),
    ];
    for (edit, rule) in cases {
        assert_eq!(
            part_row(&flags(edit), 2, &h),
            expect(HOST, rule),
            "{rule:?}"
        );
    }
    // The host facts alone are enough, without the volume flags.
    let mut by_host = host();
    by_host.pagefile_volumes = vec![e_id()];
    assert_eq!(
        part_row(&disk1(), 2, &by_host),
        expect(HOST, Rule::Pagefile)
    );
}

#[test]
fn bitlocker_rows() {
    let h = host();
    let locked = e_with(|p| p.volume.as_mut().unwrap().bitlocker = BitLocker::Locked);
    assert_eq!(
        part_row(&locked, 2, &h),
        expect(KIND, Rule::BitLockerLocked)
    );
    let on = e_with(|p| p.volume.as_mut().unwrap().bitlocker = BitLocker::On);
    assert_eq!(
        part_row(&on, 2, &h),
        expect("Y Y Y x x - B B Y Y", Rule::BitLockerOn)
    );
    let unknown = e_with(|p| p.volume.as_mut().unwrap().bitlocker = BitLocker::Unknown);
    assert_eq!(part_row(&unknown, 2, &h), expect(DATA, Rule::Unsupported));
    let checks = checks(
        OpClass::Delete,
        &Spot::Partition(&unknown, &unknown.partitions[2]),
        &h,
    );
    assert!(
        checks.iter().all(|c| c.ok),
        "unknown BitLocker never blocks in the GUI"
    );
    assert!(
        checks
            .iter()
            .any(|c| c.text.contains("checked before running"))
    );
}

#[test]
fn data_volumes_fixed_and_removable() {
    let h = host();
    assert_eq!(part_row(&disk1(), 2, &h), expect(DATA, Rule::Unsupported));
    let mut removable = disk1();
    removable.removable = true;
    assert_eq!(part_row(&removable, 2, &h), expect(DATA, Rule::Unsupported));
}

#[test]
fn raw_and_foreign_partitions() {
    let h = host();
    let raw = e_with(|p| p.volume = None);
    assert_eq!(
        part_row(&raw, 2, &h),
        expect("x x x T T - x x x x", Rule::NoFileSystem)
    );
    let foreign = |part: &mut Partition| {
        part.kind = PartKind::Foreign(ForeignFs::Linux);
        part.type_id = guid::LINUX_FS.into();
        part.volume = None;
    };
    let other = e_with(foreign);
    assert_eq!(
        part_row(&other, 2, &h),
        expect("x x x T T - x x x x", Rule::ForeignFs)
    );
    let mut system = e_with(foreign);
    system.system_disk = true;
    let row = part_row(&system, 2, &h);
    assert_eq!(row[0], Cell::No(Rule::ForeignFs));
    assert_eq!(row[3], Cell::No(Rule::ForeignOnSystemDisk));
    assert_eq!(row[4], Cell::No(Rule::ForeignOnSystemDisk));
    assert_eq!(row[5], Cell::Na);
    assert!(row[6..].iter().all(|c| *c == Cell::No(Rule::ForeignFs)));
}

#[test]
fn unallocated_space_offers_only_a_new_volume_and_mbr_full_refuses_it() {
    let h = host();
    let disk = disk1();
    let free = Spot::Free(&disk, disk.free[0]);
    assert_eq!(
        row_of(&free, &h),
        expect("- - - - - Y - - - -", Rule::Unsupported)
    );
    let mut mbr = disk1();
    mbr.style = crate::model::TableStyle::Mbr;
    mbr.partitions.push(mbr.partitions[0].clone());
    let full = Spot::Free(&mbr, mbr.free[0]);
    assert_eq!(
        combined(OpClass::NewVolume, &full, &h),
        Cell::No(Rule::MbrFull)
    );
    assert!(!checks(OpClass::NewVolume, &full, &h)[0].ok);
}

#[test]
fn disk_states_and_platforms_refuse_everything() {
    let h = host();
    let edits: [Edit<Disk>; 3] = [
        (|d| d.managed = Some(Managed::Dynamic), Rule::Managed),
        (|d| d.offline = true, Rule::Offline),
        (|d| d.read_only = true, Rule::ReadOnly),
    ];
    for (edit, rule) in edits {
        let mut disk = disk1();
        edit(&mut disk);
        assert_eq!(part_row(&disk, 2, &h), expect(ALL, rule), "{rule:?}");
        let free = Spot::Free(&disk, disk.free[0]);
        assert_eq!(combined(OpClass::NewVolume, &free, &h), Cell::No(rule));
    }
    for (platform, rule) in [
        (Platform::MacStore, Rule::Store),
        (Platform::Linux, Rule::NotWindows),
        (Platform::MacFull, Rule::NotWindows),
    ] {
        let mut h = host();
        h.platform = platform;
        assert_eq!(part_row(&disk1(), 2, &h), expect(ALL, rule));
        let disk = disk1();
        assert_eq!(
            allowed(OpClass::Analyze, &Spot::Disk(&disk), &h, None),
            Allow::No(block(rule, ""))
        );
    }
}

#[test]
fn windows_volume_precedence_lists_every_failing_rule() {
    let disk = disk0();
    let c = &disk.partitions[2];
    let spot = Spot::Partition(&disk, c);
    let h = host();
    let Allow::No(refusal) = allowed(OpClass::Format, &spot, &h, None) else {
        panic!("C: format must be refused");
    };
    assert_eq!(refusal.rule, Rule::Boot);
    assert_eq!(refusal.text, "C: is the Windows volume.");
    let failing: Vec<Rule> = checks(OpClass::Format, &spot, &h)
        .into_iter()
        .filter(|c| !c.ok)
        .map(|c| c.rule)
        .collect();
    let all = [
        Rule::Boot,
        Rule::App,
        Rule::Profile,
        Rule::Pagefile,
        Rule::Hibernation,
    ];
    assert_eq!(failing, all);
    assert!(repair_at_restart(&spot, &h));
    assert_eq!(allowed(OpClass::Label, &spot, &h, None), Allow::Yes);
    assert!(!applicable(OpClass::NewVolume, &spot, &h));
}

#[test]
fn fat_and_refs_rows() {
    let h = host();
    let fat = e_with(|p| p.volume.as_mut().unwrap().fs = FsKind::Fat32);
    let row = part_row(&fat, 2, &h);
    let unsupported = Cell::No(Rule::Unsupported);
    assert_eq!(
        (row[2], row[6], row[7]),
        (unsupported, unsupported, unsupported)
    );
    let mut fat_ssd = fat.clone();
    fat_ssd.media = Media::Ssd;
    assert_eq!(part_row(&fat_ssd, 2, &h)[2], Cell::Yes, "TRIM still runs");
    let refs = e_with(|p| p.volume.as_mut().unwrap().fs = FsKind::Refs);
    let row = part_row(&refs, 2, &h);
    assert_eq!(
        (row[0], row[1], row[3]),
        (unsupported, unsupported, Cell::Typed)
    );
}
