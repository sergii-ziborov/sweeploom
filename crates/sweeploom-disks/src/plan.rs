//! Plans and typed tokens for operations. Owner: D2.
//!
//! `plan` resolves the target in a snapshot, runs the safety table, validates the
//! operation's parameters and draws the before/after bars. A refusal of the whole
//! operation is an `Err(Block)`; a parameter the user can still fix (label, size, letter)
//! is a failing line in `Plan.checks`, which keeps the confirm button disabled.

use crate::fingerprint;
use crate::model::{Disk, DiskSnapshot, Extent, PartKind, Partition};
use crate::model_more::Analysis;
use crate::model_ops::{Allow, Block, Check, OpClass, OpKind, RepairMode, Rule, Spot, Target};
use crate::model_plan::Plan;
use crate::model_volume::FsKind;
use crate::safety::{self, name_of, used_of};

#[path = "plan_bars.rs"]
mod bars;
#[path = "plan_checks.rs"]
mod param_checks;

pub use bars::{FREE_SUFFIX, after_parts, bar_parts, is_free};
pub use param_checks::{FAT32_MAX, UNITS, fit, free_letters, label_limit, label_problem};

/// One mebibyte: every new extent and size is aligned to it.
pub const MIB: u64 = 1 << 20;
/// Smallest partition Windows creates.
pub const MIN_PART: u64 = 16 * MIB;

/// Which column of the safety table an operation is. `Resize` is Shrink or Extend by
/// comparing with the current size.
#[must_use]
pub fn class_of(op: &OpKind, part: Option<&Partition>) -> OpClass {
    match op {
        OpKind::Check => OpClass::Check,
        OpKind::Repair {
            mode: RepairMode::Scan,
        } => OpClass::Check,
        OpKind::Repair { .. } => OpClass::Repair,
        OpKind::Optimize { .. } => OpClass::Optimize,
        OpKind::Format { .. } => OpClass::Format,
        OpKind::Delete => OpClass::Delete,
        OpKind::NewVolume { .. } => OpClass::NewVolume,
        OpKind::Resize { new_size } => {
            if part.is_some_and(|p| *new_size < p.extent.size) {
                OpClass::Shrink
            } else {
                OpClass::Extend
            }
        }
        OpKind::SetLetter { .. } => OpClass::Letter,
        OpKind::SetLabel { .. } => OpClass::Label,
        OpKind::Analyze => OpClass::Analyze,
        OpKind::Clone { .. } => OpClass::Clone,
    }
}

/// What the user must type to confirm a destructive operation on `part`: the drive letter
/// with a colon ("E:"), or `DISK n PART m` for a partition without a letter or with a file
/// system Windows cannot read. `None` for partitions that are never erased.
#[must_use]
pub fn token_for(disk: &Disk, part: &Partition) -> Option<String> {
    match part.kind {
        PartKind::Efi
        | PartKind::Msr
        | PartKind::Recovery
        | PartKind::Extended
        | PartKind::LdmMetadata
        | PartKind::LdmData
        | PartKind::StorageSpaces => return None,
        PartKind::Basic | PartKind::Foreign(_) | PartKind::Unknown => {}
    }
    let lettered = part.volume.as_ref().filter(|volume| {
        part.kind == PartKind::Basic
            && !matches!(volume.fs, FsKind::Raw | FsKind::Unreadable)
            && !volume.letters.is_empty()
    });
    Some(match lettered {
        Some(volume) => format!("{}:", volume.letters[0].to_ascii_uppercase()),
        None => format!("DISK {} PART {}", disk.id.number, part.number),
    })
}

/// The typed text matches the token: case-insensitive, surrounding and repeated spaces ignored.
#[must_use]
pub fn token_matches(expected: &str, typed: &str) -> bool {
    let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    !expected.trim().is_empty() && squash(expected).eq_ignore_ascii_case(&squash(typed))
}

fn changed(text: &str) -> Block {
    Block {
        rule: Rule::LayoutChanged,
        text: text.to_owned(),
    }
}

/// The disk `id` names: the one disk with both its number and its identity. `None` when
/// none matches, or when two disks share the identity (sticks flashed from one image
/// carry the same MBR signature), so the wrong one can never be picked.
#[must_use]
pub fn find_disk<'a>(disks: &'a [Disk], id: &crate::model::DiskId) -> Option<&'a Disk> {
    let mut same = disks.iter().filter(|disk| disk.id.unique == id.unique);
    let first = same.next()?;
    (same.next().is_none() && first.id.number == id.number).then_some(first)
}

/// The disk, and the partition or free extent `target` names, in `snap`.
pub fn resolve<'a>(
    snap: &'a DiskSnapshot,
    op: &OpKind,
    target: &Target,
) -> Result<(&'a Disk, Option<&'a Partition>, Option<Extent>), Block> {
    let disk = find_disk(&snap.disks, &target.disk)
        .ok_or_else(|| changed("The disk is gone or changed; it was read again."))?;
    match op {
        OpKind::Analyze | OpKind::Clone { .. } => Ok((disk, None, None)),
        OpKind::NewVolume { .. } => disk
            .free
            .iter()
            .find(|gap| **gap == target.extent)
            .map(|gap| (disk, None, Some(*gap)))
            .ok_or_else(|| changed("The free space moved; the layout was read again.")),
        _ => {
            let part = disk
                .partitions
                .iter()
                .find(|part| part.extent == target.extent)
                .ok_or_else(|| changed("The partition moved or is gone; nothing was done."))?;
            let volume = part.volume.as_ref().map(|v| &v.id);
            if target.volume.is_some() && target.volume.as_ref() != volume {
                return Err(changed(
                    "A different volume sits there now; nothing was done.",
                ));
            }
            Ok((disk, Some(part), None))
        }
    }
}

/// Build the dialog's plan for `op` on `target`, or the rule that refuses it.
pub fn plan(
    snap: &DiskSnapshot,
    op: &OpKind,
    target: &Target,
    analysis: Option<&Analysis>,
) -> Result<Plan, Block> {
    let (disk, part, gap) = resolve(snap, op, target)?;
    let host = &snap.host;
    let spot = match (part, gap) {
        (Some(part), _) => Spot::Partition(disk, part),
        (None, Some(gap)) => Spot::Free(disk, gap),
        (None, None) => Spot::Disk(disk),
    };
    let class = class_of(op, part);
    if let (OpKind::Resize { new_size }, Some(part)) = (op, part)
        && *new_size == part.extent.size
    {
        return Err(Block {
            rule: Rule::OutOfBounds,
            text: format!("Pick a new size for {}.", name_of(part)),
        });
    }
    // Analyze reads the whole disk, so a disk row (managed, offline) does not refuse it.
    let allow = safety::allowed(class, &spot, host, analysis);
    let mut token = match &allow {
        Allow::No(refusal) => return Err(refusal.clone()),
        Allow::Typed(token) => Some(token.clone()),
        Allow::Yes | Allow::Bounded { .. } => None,
    };
    let mut checks = safety::checks(class, &spot, host);
    let op = param_checks::validate(op, snap, &spot, &allow, &mut checks);
    let mut erases = match (&op, part) {
        (OpKind::Format { .. } | OpKind::Delete, Some(part)) => {
            Some(used_of(part).unwrap_or(part.extent.size))
        }
        _ => None,
    };
    let mut before = bar_parts(disk, host);
    let mut after = after_parts(disk, host, &op, target.extent);
    if let OpKind::Clone { destination } = &op {
        let destination = destination
            .as_ref()
            .ok_or_else(|| changed("Choose a destination disk; nothing was done."))?;
        let destination = find_disk(&snap.disks, destination)
            .ok_or_else(|| changed("The destination is gone or changed; choose it again."))?;
        if let Some(refusal) = crate::clone::destination_block(disk, destination) {
            return Err(refusal);
        }
        checks.push(Check {
            rule: Rule::LayoutChanged,
            ok: true,
            text: format!(
                "Everything on Disk {} · {} will be overwritten.",
                destination.id.number, destination.model
            ),
        });
        before = bar_parts(destination, host);
        after = bars::after_clone(disk, destination, host);
        erases = Some(destination.size);
        token = Some(format!("DISK {}", destination.id.number));
    }
    Ok(Plan {
        cancellable: cancellable(&op),
        op,
        target: target.clone(),
        before,
        after,
        checks,
        erases,
        token,
        fingerprint: fingerprint::of_disk(disk),
    })
}

/// The operation can stop safely while it runs: scans, optimize and Analyze.
#[must_use]
pub const fn cancellable(op: &OpKind) -> bool {
    matches!(
        op,
        OpKind::Check
            | OpKind::Repair {
                mode: RepairMode::Scan
            }
            | OpKind::Optimize { .. }
            | OpKind::Analyze
            | OpKind::Clone { .. }
    )
}

/// The first failing check as a refusal, if any.
#[must_use]
pub fn first_failure(plan: &Plan) -> Option<Block> {
    plan.checks.iter().find(|c| !c.ok).map(|c: &Check| Block {
        rule: c.rule,
        text: c.text.clone(),
    })
}

/// The plan can be confirmed: no failing check and, for a destructive operation, the
/// typed text matches the token.
#[must_use]
pub fn confirmable(plan: &Plan, typed: &str) -> bool {
    first_failure(plan).is_none()
        && plan
            .token
            .as_deref()
            .is_none_or(|token| token_matches(token, typed))
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
