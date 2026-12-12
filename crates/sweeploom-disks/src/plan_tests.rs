//! Plans: bars, tokens, parameter checks and refusals.

use super::*;
use crate::fake::FakeBackend;
use crate::fake_data::{GIB, e_id};
use crate::kinds::guid;
use crate::model::{ForeignFs, TableStyle};
use crate::model_ops::{FsChoice, OptimizeMode};
use crate::model_plan::BarPart;
use crate::{DiskBackend, DiskSnapshot};

fn snap() -> DiskSnapshot {
    FakeBackend::new().snapshot().unwrap()
}

fn target(snap: &DiskSnapshot, disk: usize, extent: Extent) -> Target {
    let volume = snap.disks[disk]
        .partitions
        .iter()
        .find(|p| p.extent == extent)
        .and_then(|p| p.volume.as_ref().map(|v| v.id.clone()));
    Target {
        disk: snap.disks[disk].id.clone(),
        extent,
        volume,
    }
}

fn part_target(snap: &DiskSnapshot, disk: usize, index: usize) -> Target {
    target(snap, disk, snap.disks[disk].partitions[index].extent)
}

fn free_parts(parts: &[BarPart]) -> Vec<Extent> {
    parts
        .iter()
        .filter(|p| is_free(p))
        .map(|p| p.extent)
        .collect()
}

fn failing(plan: &Plan) -> Vec<Rule> {
    plan.checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| c.rule)
        .collect()
}

#[test]
fn delete_merges_with_free_space_on_both_sides() {
    let mut snap = snap();
    let disk = &mut snap.disks[1];
    // Shrink D: by 200 GiB so E: has free space before and after it.
    disk.partitions[1].extent.size -= 200 * GIB;
    let gap = Extent::new(disk.partitions[1].extent.end(), 200 * GIB);
    disk.free.insert(0, gap);
    let plan = plan(&snap, &OpKind::Delete, &part_target(&snap, 1, 2), None).unwrap();
    let disk = &snap.disks[1];
    let merged = free_parts(&plan.after);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].offset, gap.offset);
    assert_eq!(merged[0].end(), disk.free[1].end());
    assert!(plan.after.iter().any(|p| is_free(p) && p.changed));
    assert_eq!(plan.erases, Some(312 * GIB));
    assert_eq!(plan.token.as_deref(), Some("E:"));
    assert_eq!(plan.fingerprint, crate::fingerprint::of_disk(disk));
    assert!(!plan.cancellable);
}

#[test]
fn shrink_leaves_free_space_right_after() {
    let snap = snap();
    let d = snap.disks[1].partitions[1].extent;
    let op = OpKind::Resize {
        new_size: 1000 * GIB,
    };
    let plan = plan(&snap, &op, &part_target(&snap, 1, 1), None).unwrap();
    assert!(failing(&plan).is_empty(), "{:?}", plan.checks);
    let d_after = plan
        .after
        .iter()
        .find(|p| p.extent.offset == d.offset)
        .unwrap();
    assert_eq!(d_after.extent.size, 1000 * GIB);
    assert!(d_after.changed);
    let gaps = free_parts(&plan.after);
    assert_eq!(gaps[0], Extent::new(d.offset + 1000 * GIB, 200 * GIB));
    assert_eq!(plan.token, None);
}

#[test]
fn extend_consumes_only_adjacent_free_space() {
    let snap = snap();
    let e = snap.disks[1].partitions[2].extent;
    let gap = snap.disks[1].free[0];
    let op = OpKind::Resize {
        new_size: e.size + 100 * GIB,
    };
    let plan = plan(&snap, &op, &part_target(&snap, 1, 2), None).unwrap();
    let gaps = free_parts(&plan.after);
    assert_eq!(
        gaps,
        [Extent::new(gap.offset + 100 * GIB, gap.size - 100 * GIB)]
    );
    let too_far = OpKind::Resize {
        new_size: e.size + gap.size + GIB,
    };
    let plan = super::plan(&snap, &too_far, &part_target(&snap, 1, 2), None).unwrap();
    assert_eq!(failing(&plan), [Rule::OutOfBounds]);
    let all = OpKind::Resize {
        new_size: e.size + gap.size,
    };
    let plan = super::plan(&snap, &all, &part_target(&snap, 1, 2), None).unwrap();
    assert!(free_parts(&plan.after).is_empty(), "the whole gap is used");
}

#[test]
fn a_new_volume_aligns_to_one_mib_and_clamps_to_the_gap() {
    let snap = snap();
    let gap = snap.disks[1].free[0];
    let op = OpKind::NewVolume {
        extent: Extent::new(gap.offset + 1, gap.size * 2),
        fs: FsChoice::Ntfs,
        label: "Media".into(),
        letter: Some('f'),
    };
    let plan = plan(&snap, &op, &target(&snap, 1, gap), None).unwrap();
    let OpKind::NewVolume { extent, letter, .. } = &plan.op else {
        panic!("the op stays a new volume");
    };
    assert_eq!(extent.offset, gap.offset + MIB);
    assert_eq!(extent.offset % MIB, 0);
    assert_eq!(extent.end(), gap.end() / MIB * MIB);
    assert_eq!(*letter, Some('F'));
    assert!(failing(&plan).is_empty(), "{:?}", plan.checks);
    assert_eq!(plan.token, None, "a new volume erases nothing");
    let taken = OpKind::NewVolume {
        extent: gap,
        fs: FsChoice::Fat32,
        label: "WAY TOO LONG LABEL".into(),
        letter: Some('C'),
    };
    let plan = super::plan(&snap, &taken, &target(&snap, 1, gap), None).unwrap();
    assert_eq!(
        failing(&plan),
        [Rule::Unsupported, Rule::BadLabel, Rule::Unsupported]
    );
}

#[test]
fn a_full_mbr_disk_refuses_a_new_volume() {
    let mut snap = snap();
    let disk = &mut snap.disks[1];
    disk.style = TableStyle::Mbr;
    disk.partitions.push(disk.partitions[0].clone());
    let gap = disk.free[0];
    let op = OpKind::NewVolume {
        extent: gap,
        fs: FsChoice::Ntfs,
        label: String::new(),
        letter: None,
    };
    let refusal = plan(&snap, &op, &target(&snap, 1, gap), None).unwrap_err();
    assert_eq!(refusal.rule, Rule::MbrFull);
}

#[test]
fn tokens_are_the_letter_or_disk_and_part() {
    let mut snap = snap();
    let disk = &snap.disks[1];
    assert_eq!(token_for(disk, &disk.partitions[2]).as_deref(), Some("E:"));
    assert_eq!(token_for(disk, &disk.partitions[0]), None, "MSR");
    let part = &mut snap.disks[1].partitions[2];
    part.kind = PartKind::Foreign(ForeignFs::Linux);
    part.type_id = guid::LINUX_FS.into();
    part.volume = None;
    let disk = &snap.disks[1];
    assert_eq!(
        token_for(disk, &disk.partitions[2]).as_deref(),
        Some("DISK 1 PART 3")
    );
    assert!(token_matches("E:", " e: "));
    assert!(token_matches("DISK 1 PART 3", "disk 1  part 3"));
    assert!(!token_matches("E:", "E"));
    assert!(!token_matches("", ""));
}

#[test]
fn format_needs_the_token_and_a_valid_label() {
    let snap = snap();
    let op = |label: &str, fs| OpKind::Format {
        fs,
        label: label.into(),
        quick: true,
        unit: None,
    };
    let t = part_target(&snap, 1, 2);
    let plan_ok = plan(&snap, &op("Archive", FsChoice::ExFat), &t, None).unwrap();
    assert!(!confirmable(&plan_ok, "E"));
    assert!(confirmable(&plan_ok, "e:"));
    let after = plan_ok.after.iter().find(|p| p.extent == t.extent).unwrap();
    assert!(after.title.contains("Archive") && after.changed);
    assert_eq!(after.used, Some(0.0));
    let bad = plan(&snap, &op("a.b", FsChoice::Ntfs), &t, None).unwrap();
    assert_eq!(failing(&bad), [Rule::BadLabel]);
    assert!(!confirmable(&bad, "E:"));
    let fat = plan(&snap, &op("X", FsChoice::Fat32), &t, None).unwrap();
    assert_eq!(failing(&fat), [Rule::Unsupported], "FAT32 only up to 32 GB");
    let c = part_target(&snap, 0, 2);
    assert_eq!(
        plan(&snap, &op("", FsChoice::Ntfs), &c, None)
            .unwrap_err()
            .rule,
        Rule::Boot
    );
}

#[test]
fn modes_letters_and_moved_targets() {
    let snap = snap();
    let c = part_target(&snap, 0, 2);
    let spot_fix = OpKind::Repair {
        mode: RepairMode::SpotFix,
    };
    assert_eq!(
        failing(&plan(&snap, &spot_fix, &c, None).unwrap()),
        [Rule::InUse]
    );
    let at_restart = OpKind::Repair {
        mode: RepairMode::AtRestart,
    };
    assert!(failing(&plan(&snap, &at_restart, &c, None).unwrap()).is_empty());
    let defrag = OpKind::Optimize {
        mode: OptimizeMode::Defrag,
    };
    assert_eq!(
        failing(&plan(&snap, &defrag, &c, None).unwrap()),
        [Rule::Unsupported]
    );
    let d = part_target(&snap, 1, 1);
    let plan_d = plan(&snap, &defrag, &d, None).unwrap();
    assert!(failing(&plan_d).is_empty() && plan_d.cancellable);
    let letter = OpKind::SetLetter { letter: Some('C') };
    assert_eq!(
        failing(&plan(&snap, &letter, &d, None).unwrap()),
        [Rule::Unsupported]
    );
    let letter = OpKind::SetLetter { letter: Some('q') };
    let plan_q = plan(&snap, &letter, &d, None).unwrap();
    assert_eq!(plan_q.op, OpKind::SetLetter { letter: Some('Q') });
    let mut moved = d.clone();
    moved.extent.offset += MIB;
    assert_eq!(
        plan(&snap, &OpKind::Delete, &moved, None).unwrap_err().rule,
        Rule::LayoutChanged
    );
    let mut swapped = d;
    swapped.volume = Some(e_id());
    assert_eq!(
        plan(&snap, &OpKind::Delete, &swapped, None)
            .unwrap_err()
            .rule,
        Rule::LayoutChanged
    );
    let same = OpKind::Resize {
        new_size: snap.disks[1].partitions[2].extent.size,
    };
    assert_eq!(
        plan(&snap, &same, &part_target(&snap, 1, 2), None)
            .unwrap_err()
            .rule,
        Rule::OutOfBounds
    );
    let analyze = plan(&snap, &OpKind::Analyze, &part_target(&snap, 0, 0), None).unwrap();
    assert!(analyze.token.is_none() && analyze.cancellable);
    assert_eq!(free_letters(&snap)[0], 'F');
}
