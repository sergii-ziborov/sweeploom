//! Shrink and Extend bounds (section 7.2 of the spec). Part of `safety`. Owner: D2.

use super::{GIB, MIB, block, gap_after, name_of, round_up_gib};
use crate::model::{Disk, PartKind, Partition};
use crate::model_more::Analysis;
use crate::model_ops::{Block, OpClass, Rule};
use crate::model_volume::HostFacts;
use crate::safety_rules::size_text;

/// Used bytes of the partition's volume, when Windows could read its size.
#[must_use]
pub fn used_of(part: &Partition) -> Option<u64> {
    let volume = part.volume.as_ref()?;
    (volume.total > 0).then(|| volume.total.saturating_sub(volume.free))
}

fn is_boot(part: &Partition, host: &HostFacts) -> bool {
    part.volume
        .as_ref()
        .is_some_and(|v| v.flags.boot || host.boot_volume.as_ref() == Some(&v.id))
}

/// Smallest size of the Windows volume that keeps max(10 % of the new size, 20 GiB) free.
#[must_use]
pub const fn boot_min(used: u64) -> u64 {
    let by_floor = used + 20 * GIB;
    let by_share = (used as u128 * 10).div_ceil(9) as u64;
    round_up_gib(if by_floor > by_share {
        by_floor
    } else {
        by_share
    })
}

/// The sentence for a size outside the bounds.
#[must_use]
pub fn out_of_bounds_text(name: &str, new_size: u64, min: u64, max: u64, exact: bool) -> String {
    if new_size < min {
        if exact {
            format!(
                "Windows can shrink {name} to {} at the least right now (files it cannot move sit near the end).",
                size_text(min)
            )
        } else {
            format!(
                "{name} can shrink to about {} at the least (an estimate; Analyze as admin gives the exact limit).",
                size_text(min)
            )
        }
    } else {
        format!("{name} can grow to {} at the most.", size_text(max))
    }
}

/// Why `part` cannot grow: the sentence names the Recovery partition when it is the neighbor.
#[must_use]
pub fn no_room_text(disk: &Disk, part: &Partition) -> String {
    let name = name_of(part);
    let next = disk
        .partitions
        .iter()
        .filter(|other| other.extent.offset >= part.extent.end())
        .min_by_key(|other| other.extent.offset);
    match next {
        Some(next) if next.kind == PartKind::Recovery => format!(
            "{name} can grow only into free space right after it. The Recovery partition sits there."
        ),
        _ => block(Rule::NoAdjacentFree, &name).text,
    }
}

/// `(min, max, exact)` for Shrink (max is the current size) or Extend (min is the current
/// size). Exact bounds come from an Analyze result for this very extent.
pub fn bounds(
    op: OpClass,
    disk: &Disk,
    part: &Partition,
    host: &HostFacts,
    analysis: Option<&Analysis>,
) -> Result<(u64, u64, bool), Block> {
    let name = name_of(part);
    let current = part.extent.size;
    let used = used_of(part).ok_or_else(|| Block {
        rule: Rule::Unsupported,
        text: format!("The used space on {name} is unknown, so it can't be resized."),
    })?;
    let supported = analysis
        .and_then(|a| a.supported.iter().find(|(e, _, _)| *e == part.extent))
        .map(|(_, lo, hi)| (*lo, *hi));
    let (mut min, max, exact) = match supported {
        Some((lo, hi)) => (lo.max(used + GIB).div_ceil(MIB) * MIB, hi, true),
        None => (
            round_up_gib(used + (used / 10).max(GIB)),
            current + gap_after(disk, part).map_or(0, |gap| gap.size),
            false,
        ),
    };
    if is_boot(part, host) {
        min = min.max(boot_min(used));
    }
    match op {
        OpClass::Shrink if min < current => Ok((min, current, exact)),
        OpClass::Shrink => Err(Block {
            rule: Rule::OutOfBounds,
            text: format!(
                "{name} can't shrink right now: it needs at least {} to keep enough free space.",
                size_text(min)
            ),
        }),
        OpClass::Extend if max >= current + MIB => Ok((current, max, exact)),
        OpClass::Extend => Err(Block {
            rule: Rule::NoAdjacentFree,
            text: no_room_text(disk, part),
        }),
        _ => Err(block(Rule::Unsupported, "")),
    }
}
