//! Before and after bars of a plan. Part of `plan`. Owner: D2.
//!
//! Unallocated space is a `BarPart` with `kind: PartKind::Unknown`, `used: None` and a
//! title ending in [`FREE_SUFFIX`] ("263 GB free"); [`is_free`] tells it apart.

use super::{MIB, MIN_PART};
use crate::model::{Disk, Extent, PartKind, Partition};
use crate::model_ops::OpKind;
use crate::model_plan::BarPart;
use crate::model_volume::{FsKind, HostFacts};
use crate::safety::name_of;
use crate::safety_rules::size_text;

/// How the title of a free segment ends.
pub const FREE_SUFFIX: &str = " free";

/// The segment is unallocated space.
#[must_use]
pub fn is_free(part: &BarPart) -> bool {
    part.kind == PartKind::Unknown && part.used.is_none() && part.title.ends_with(FREE_SUFFIX)
}

fn free_part(extent: Extent, changed: bool) -> BarPart {
    BarPart {
        extent,
        kind: PartKind::Unknown,
        title: format!("{}{FREE_SUFFIX}", size_text(extent.size)),
        used: None,
        changed,
        boot: false,
    }
}

fn title(part: &Partition, size: u64) -> String {
    let name = name_of(part);
    let label = part
        .volume
        .as_ref()
        .filter(|v| !v.letters.is_empty() && !v.label.is_empty())
        .map(|v| format!(" {}", v.label))
        .unwrap_or_default();
    format!("{name}{label} \u{b7} {}", size_text(size))
}

fn part_of(part: &Partition, host: &HostFacts) -> BarPart {
    let volume = part.volume.as_ref();
    BarPart {
        extent: part.extent,
        kind: part.kind,
        title: title(part, part.extent.size),
        used: volume
            .filter(|v| v.total > 0)
            .map(|v| (v.total.saturating_sub(v.free)) as f32 / v.total as f32),
        changed: false,
        boot: volume.is_some_and(|v| v.flags.boot || host.boot_volume.as_ref() == Some(&v.id)),
    }
}

/// The disk as a bar: partitions and free gaps, by offset.
#[must_use]
pub fn bar_parts(disk: &Disk, host: &HostFacts) -> Vec<BarPart> {
    let mut parts: Vec<BarPart> = disk.partitions.iter().map(|p| part_of(p, host)).collect();
    parts.extend(disk.free.iter().map(|gap| free_part(*gap, false)));
    parts.sort_by_key(|part| part.extent.offset);
    parts
}

/// Merge free neighbors (closer than the smallest partition), drop slivers, retitle.
fn settle(mut parts: Vec<BarPart>) -> Vec<BarPart> {
    parts.sort_by_key(|part| part.extent.offset);
    let mut out: Vec<BarPart> = Vec::with_capacity(parts.len());
    for part in parts {
        if let Some(last) = out.last_mut()
            && is_free(last)
            && is_free(&part)
            && part.extent.offset.saturating_sub(last.extent.end()) < MIN_PART
        {
            last.extent.size = part.extent.end() - last.extent.offset;
            last.changed |= part.changed;
            continue;
        }
        out.push(part);
    }
    out.retain(|part| !is_free(part) || part.extent.size >= MIN_PART);
    for part in out.iter_mut().filter(|part| is_free(part)) {
        *part = free_part(part.extent, part.changed);
    }
    out
}

fn fs_name(fs: crate::model_ops::FsChoice) -> &'static str {
    match fs {
        crate::model_ops::FsChoice::Ntfs => "NTFS",
        crate::model_ops::FsChoice::ExFat => "exFAT",
        crate::model_ops::FsChoice::Fat32 => "FAT32",
    }
}

/// The bar after `op` runs on the partition or gap at `at`.
#[must_use]
pub fn after_parts(disk: &Disk, host: &HostFacts, op: &OpKind, at: Extent) -> Vec<BarPart> {
    let mut parts = bar_parts(disk, host);
    let source = disk.partitions.iter().find(|p| p.extent == at);
    let Some(index) = parts.iter().position(|p| p.extent == at) else {
        return parts;
    };
    match op {
        OpKind::Delete => parts[index] = free_part(at, true),
        OpKind::Resize { new_size } => {
            let new_size = *new_size;
            let old_end = at.end();
            parts[index].extent.size = new_size;
            parts[index].changed = true;
            if let Some(part) = source {
                parts[index].title = title(part, new_size);
            }
            let new_end = at.offset + new_size;
            if new_end < old_end {
                parts.push(free_part(Extent::new(new_end, old_end - new_end), false));
            } else if let Some(next) = parts.iter_mut().find(|p| {
                is_free(p) && p.extent.offset >= old_end && p.extent.offset < old_end + MIB
            }) {
                let end = next.extent.end();
                next.extent = Extent::new(new_end.min(end), end.saturating_sub(new_end));
            }
        }
        OpKind::NewVolume {
            extent,
            fs,
            label,
            letter,
        } => {
            parts.remove(index);
            if extent.offset > at.offset {
                parts.push(free_part(
                    Extent::new(at.offset, extent.offset - at.offset),
                    false,
                ));
            }
            if at.end() > extent.end() {
                parts.push(free_part(
                    Extent::new(extent.end(), at.end() - extent.end()),
                    false,
                ));
            }
            let name = letter.map_or_else(|| fs_name(*fs).to_owned(), |l| format!("{l}:"));
            let shown = if label.is_empty() {
                name
            } else {
                format!("{name} {label}")
            };
            parts.push(BarPart {
                extent: *extent,
                kind: PartKind::Basic,
                title: format!("{shown} \u{b7} {}", size_text(extent.size)),
                used: Some(0.0),
                changed: true,
                boot: false,
            });
        }
        _ => {
            if let Some(part) = source {
                let mut edited = part.clone();
                edit_volume(&mut edited, op);
                let fresh = part_of(&edited, host);
                parts[index] = BarPart {
                    changed: true,
                    ..fresh
                };
            }
        }
    }
    settle(parts)
}

/// The destination as it looks after a whole-disk clone, including any tail left
/// unallocated when the destination is larger than the source.
#[must_use]
pub fn after_clone(source: &Disk, destination: &Disk, host: &HostFacts) -> Vec<BarPart> {
    let mut parts = bar_parts(source, host);
    if destination.size > source.size {
        parts.push(free_part(
            Extent::new(source.size, destination.size - source.size),
            true,
        ));
    }
    for part in &mut parts {
        part.changed = true;
    }
    settle(parts)
}

/// The partition as it looks after a format, letter or label change.
fn edit_volume(part: &mut Partition, op: &OpKind) {
    let Some(volume) = part.volume.as_mut() else {
        return;
    };
    match op {
        OpKind::Format { fs, label, .. } => {
            volume.fs = match fs {
                crate::model_ops::FsChoice::Ntfs => FsKind::Ntfs,
                crate::model_ops::FsChoice::ExFat => FsKind::ExFat,
                crate::model_ops::FsChoice::Fat32 => FsKind::Fat32,
            };
            label.clone_into(&mut volume.label);
            volume.free = volume.total;
        }
        OpKind::SetLetter { letter } => volume.letters = letter.iter().copied().collect(),
        OpKind::SetLabel { label } => label.clone_into(&mut volume.label),
        _ => {}
    }
}
