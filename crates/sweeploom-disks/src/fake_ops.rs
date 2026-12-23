//! Applies an operation to the fake machine's in-memory layout, so the Drives tab
//! visibly changes after a fake run. No safety rules here: the GUI and helper own those.

use crate::fake_build::new_volume_id;
use crate::fake_data::MIB;
use crate::kinds::guid;
use crate::model::{Disk, Extent, PartKind, Partition};
use crate::model_ops::{FsChoice, OpKind, Target};
use crate::model_volume::{BitLocker, FsKind, VolFlags, Volume};

/// Unallocated gaps of at least 16 MiB between 1 MiB and the end of the disk minus 1 MiB.
#[must_use]
pub fn gaps(disk: &Disk) -> Vec<Extent> {
    let min = 16 * MIB;
    let end = disk.size.saturating_sub(MIB);
    let mut parts: Vec<Extent> = disk.partitions.iter().map(|p| p.extent).collect();
    parts.sort_by_key(|extent| extent.offset);
    let mut at = MIB;
    let mut out = Vec::new();
    for extent in parts {
        if extent.offset.saturating_sub(at) >= min {
            out.push(Extent::new(at, extent.offset - at));
        }
        at = at.max(extent.end());
    }
    if end.saturating_sub(at) >= min {
        out.push(Extent::new(at, end - at));
    }
    out
}

fn fs_of(choice: FsChoice) -> (FsKind, &'static str, u32) {
    match choice {
        FsChoice::Ntfs => (FsKind::Ntfs, "NTFS", 4096),
        FsChoice::ExFat => (FsKind::ExFat, "exFAT", 131_072),
        FsChoice::Fat32 => (FsKind::Fat32, "FAT32", 4096),
    }
}

fn fresh_volume(number: u32, size: u64, fs: FsChoice, label: &str, letter: Option<char>) -> Volume {
    let (kind, name, cluster) = fs_of(fs);
    let total = size.saturating_sub(MIB);
    Volume {
        id: new_volume_id(100 + number),
        letters: letter.into_iter().collect(),
        mount_points: letter
            .into_iter()
            .map(|l| format!("{l}:\\").into())
            .collect(),
        label: label.to_owned(),
        fs: kind,
        fs_name: name.to_owned(),
        cluster,
        total,
        free: total - total / 200,
        flags: VolFlags::default(),
        bitlocker: BitLocker::Off,
    }
}

/// Apply `op` to the disk `target` names.
pub(crate) fn apply(disks: &mut [Disk], target: &Target, op: &OpKind) -> Result<(), String> {
    if let OpKind::Clone { destination } = op {
        let destination = destination.as_ref().ok_or("choose a destination")?;
        let source_index = disks
            .iter()
            .position(|disk| disk.id == target.disk)
            .ok_or("the source disk is gone")?;
        let destination_index = disks
            .iter()
            .position(|disk| &disk.id == destination)
            .ok_or("the destination disk is gone")?;
        if source_index == destination_index {
            return Err("choose a different destination".to_owned());
        }
        let source = disks[source_index].clone();
        let destination = &mut disks[destination_index];
        destination.style = source.style;
        destination.partitions = source.partitions;
        destination.free = gaps(destination);
        return Ok(());
    }
    let disk = disks
        .iter_mut()
        .find(|disk| disk.id.unique == target.disk.unique)
        .ok_or("the disk is gone")?;
    let at = disk
        .partitions
        .iter()
        .position(|part| part.extent == target.extent);
    match (op, at) {
        (
            OpKind::NewVolume {
                extent,
                fs,
                label,
                letter,
            },
            _,
        ) => {
            let number = disk.partitions.iter().map(|p| p.number).max().unwrap_or(0) + 1;
            disk.partitions.push(Partition {
                number,
                extent: *extent,
                kind: PartKind::Basic,
                type_id: guid::BASIC_DATA.to_owned(),
                guid: Some(format!(
                    "0b7e1c20-3a4d-4f6b-8c9a-{:012x}",
                    u64::from(number) * 977
                )),
                name: "Basic data partition".to_owned(),
                attributes: 0,
                volume: Some(fresh_volume(number, extent.size, *fs, label, *letter)),
            });
            disk.partitions.sort_by_key(|p| p.extent.offset);
        }
        (OpKind::Delete, Some(index)) => {
            disk.partitions.remove(index);
        }
        (OpKind::Format { fs, label, .. }, Some(index)) => {
            let part = &mut disk.partitions[index];
            let old = part.volume.take().ok_or("no volume to format")?;
            let mut fresh = fresh_volume(part.number, part.extent.size, *fs, label, None);
            fresh.id = old.id;
            fresh.letters = old.letters;
            fresh.mount_points = old.mount_points;
            fresh.flags = old.flags;
            part.volume = Some(fresh);
        }
        (OpKind::Resize { new_size }, Some(index)) => {
            let part = &mut disk.partitions[index];
            let used = part.volume.as_ref().map_or(0, |v| v.total - v.free);
            if let Some(volume) = &mut part.volume {
                volume.total = new_size.saturating_sub(MIB).max(used);
                volume.free = volume.total - used;
            }
            part.extent.size = *new_size;
        }
        (OpKind::SetLetter { letter }, Some(index)) => {
            let volume = disk.partitions[index].volume.as_mut().ok_or("no volume")?;
            volume.letters = letter.iter().copied().collect();
            volume.mount_points = letter.iter().map(|l| format!("{l}:\\").into()).collect();
        }
        (OpKind::SetLabel { label }, Some(index)) => {
            let volume = disk.partitions[index].volume.as_mut().ok_or("no volume")?;
            label.clone_into(&mut volume.label);
        }
        (OpKind::Check | OpKind::Repair { .. } | OpKind::Optimize { .. } | OpKind::Analyze, _) => {}
        _ => return Err("the partition is gone".to_owned()),
    }
    disk.free = gaps(disk);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_data::{GIB, disk1, e_id};
    use crate::model::DiskId;

    fn target(disk: &Disk, extent: Extent) -> Target {
        Target {
            disk: DiskId {
                number: disk.id.number,
                unique: disk.id.unique.clone(),
            },
            extent,
            volume: None,
        }
    }

    #[test]
    fn deleting_e_turns_it_into_free_space_next_to_the_gap() {
        let mut disks = vec![disk1()];
        let e = disks[0].partitions[2].extent;
        let t = target(&disks[0], e);
        apply(&mut disks, &t, &OpKind::Delete).unwrap();
        assert_eq!(disks[0].partitions.len(), 2);
        assert_eq!(
            disks[0].free.len(),
            1,
            "the new gap merges with the old one"
        );
        assert!(disks[0].free[0].size > 600 * GIB);
    }

    #[test]
    fn format_keeps_the_letter_and_clears_the_data() {
        let mut disks = vec![disk1()];
        let e = disks[0].partitions[2].extent;
        let t = target(&disks[0], e);
        let op = OpKind::Format {
            fs: FsChoice::ExFat,
            label: "Archive".into(),
            quick: true,
            unit: None,
        };
        apply(&mut disks, &t, &op).unwrap();
        let volume = disks[0].partitions[2].volume.as_ref().unwrap();
        assert_eq!(
            (volume.label.as_str(), volume.fs),
            ("Archive", FsKind::ExFat)
        );
        assert_eq!(volume.letters, vec!['E']);
        assert_eq!(volume.id, e_id());
        assert!(volume.free > volume.total / 2 * 19 / 10);
    }

    #[test]
    fn a_new_volume_fills_the_gap_and_shrink_frees_space() {
        let mut disks = vec![disk1()];
        let gap = disks[0].free[0];
        let want = Extent::new(gap.offset, 200 * GIB);
        let t = target(&disks[0], want);
        let op = OpKind::NewVolume {
            extent: want,
            fs: FsChoice::Ntfs,
            label: "New".into(),
            letter: Some('F'),
        };
        apply(&mut disks, &t, &op).unwrap();
        assert_eq!(disks[0].partitions.len(), 4);
        assert_eq!(disks[0].free.len(), 1);
        let d = disks[0].partitions[1].extent;
        let t = target(&disks[0], d);
        apply(
            &mut disks,
            &t,
            &OpKind::Resize {
                new_size: 1000 * GIB,
            },
        )
        .unwrap();
        assert_eq!(disks[0].partitions[1].extent.size, 1000 * GIB);
        assert!(disks[0].free.iter().any(|g| g.size >= 200 * GIB));
    }

    #[test]
    fn a_vanished_partition_is_an_error() {
        let mut disks = vec![disk1()];
        let t = target(&disks[0], Extent::new(5, 5));
        assert!(apply(&mut disks, &t, &OpKind::Delete).is_err());
        assert!(apply(&mut disks, &t, &OpKind::Check).is_ok());
    }
}
