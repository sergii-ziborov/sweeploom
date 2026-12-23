//! Safety rule table: which operation is allowed on which spot. Owner: D2.
//!
//! `rows` says which rows of the table in `safety_rules` describe a spot, `allowed`
//! combines their cells (the most restrictive wins) and `checks` lists every rule that
//! was evaluated, for the dialog. Bounds for Shrink and Extend follow section 7.2.

use crate::model::{Disk, Extent, PartKind, Partition, TableStyle};
use crate::model_more::Analysis;
use crate::model_ops::{Allow, Block, OpClass, Rule, Spot};
use crate::model_volume::{BitLocker, FsKind, HostFacts, Platform, Volume};
use crate::safety_rules::{Cell, Row, cell, reason_for};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// `GPT_ATTRIBUTE_PLATFORM_REQUIRED`: the platform needs this partition to work.
const GPT_PLATFORM_REQUIRED: u64 = 1;

/// A refusal with the rule's sentence.
#[must_use]
pub fn block(rule: Rule, name: &str) -> Block {
    Block {
        rule,
        text: reason_for(rule, name),
    }
}

/// How the dialog names a partition: its letter ("C:"), else its label, else its kind.
#[must_use]
pub fn name_of(part: &Partition) -> String {
    match &part.volume {
        Some(volume) if !volume.letters.is_empty() => format!("{}:", volume.letters[0]),
        Some(volume) if !volume.label.is_empty() => volume.label.clone(),
        _ => part.kind.label().to_owned(),
    }
}

fn disk_of<'a>(spot: &Spot<'a>) -> &'a Disk {
    match spot {
        Spot::Partition(disk, _) | Spot::Free(disk, _) | Spot::Disk(disk) => disk,
    }
}

fn host_rows(volume: &Volume, host: &HostFacts, rows: &mut Vec<Row>) {
    let id = &volume.id;
    let flags = volume.flags;
    if flags.boot || host.boot_volume.as_ref() == Some(id) {
        rows.push(Row::Boot);
    }
    if flags.app || host.app_volumes.contains(id) {
        rows.push(Row::App);
    }
    if flags.profile || host.profile_volume.as_ref() == Some(id) {
        rows.push(Row::Profile);
    }
    if flags.pagefile || host.pagefile_volumes.contains(id) {
        rows.push(Row::Pagefile);
    }
    if flags.hibernation {
        rows.push(Row::Hibernation);
    }
}

/// Every row of the table that describes `spot`, in precedence order.
#[must_use]
pub fn rows(spot: &Spot<'_>, host: &HostFacts) -> Vec<Row> {
    let disk = disk_of(spot);
    let mut rows = Vec::new();
    match host.platform {
        Platform::Windows => {}
        Platform::MacStore => rows.push(Row::Store),
        Platform::Linux | Platform::MacFull => rows.push(Row::NotWindows),
    }
    if disk.managed.is_some() {
        rows.push(Row::Managed);
    }
    if disk.offline {
        rows.push(Row::Offline);
    }
    if disk.read_only {
        rows.push(Row::ReadOnly);
    }
    let part = match spot {
        Spot::Partition(_, part) => part,
        Spot::Free(..) => {
            rows.push(Row::Unallocated);
            return rows;
        }
        Spot::Disk(_) => return rows,
    };
    if disk.style == TableStyle::Gpt && part.attributes & GPT_PLATFORM_REQUIRED != 0 {
        // OEM tool and recovery-image partitions often use the Basic-data type with
        // this bit; Disk Management refuses to delete them too.
        rows.push(Row::Recovery);
    }
    match part.kind {
        PartKind::Efi => rows.push(Row::Efi),
        PartKind::Msr => rows.push(Row::Msr),
        PartKind::Recovery => rows.push(Row::Recovery),
        PartKind::LdmMetadata | PartKind::LdmData | PartKind::StorageSpaces => {
            rows.push(Row::Managed);
        }
        PartKind::Foreign(_) | PartKind::Unknown if disk.system_disk => {
            rows.push(Row::ForeignSystem);
        }
        PartKind::Foreign(_) | PartKind::Unknown => rows.push(Row::ForeignOther),
        PartKind::Extended | PartKind::Basic => basic_rows(disk, part, host, &mut rows),
    }
    rows
}

fn basic_rows(disk: &Disk, part: &Partition, host: &HostFacts, rows: &mut Vec<Row>) {
    let Some(volume) = &part.volume else {
        rows.push(Row::Raw);
        return;
    };
    match volume.bitlocker {
        BitLocker::Locked => rows.push(Row::BitLockerLocked),
        BitLocker::On => rows.push(Row::BitLockerOn),
        BitLocker::Off | BitLocker::Unknown => {}
    }
    if matches!(volume.fs, FsKind::Raw | FsKind::Unreadable) {
        rows.push(Row::Raw);
        return;
    }
    host_rows(volume, host, rows);
    if volume.flags.read_only && !rows.contains(&Row::ReadOnly) {
        rows.push(Row::ReadOnly);
    }
    rows.push(if disk.removable {
        Row::DataRemovable
    } else {
        Row::DataFixed
    });
}

/// The device can be trimmed (an SSD or a thin disk that says so).
#[must_use]
pub fn trims(disk: &Disk) -> bool {
    disk.trim == Some(true) || disk.media == crate::model::Media::Ssd
}

/// Extra cells from the file system: FAT cannot be resized or defragmented, ReFS has no
/// check, other file systems Windows mounts are left alone.
fn fs_cell(op: OpClass, disk: &Disk, part: &Partition) -> Option<Cell> {
    let fs = part.volume.as_ref()?.fs;
    let unsupported = Some(Cell::No(Rule::Unsupported));
    match (fs, op) {
        (FsKind::Fat | FsKind::Fat32 | FsKind::ExFat, OpClass::Shrink | OpClass::Extend) => {
            unsupported
        }
        (FsKind::Fat | FsKind::Fat32 | FsKind::ExFat, OpClass::Optimize) if !trims(disk) => {
            unsupported
        }
        (FsKind::Refs, OpClass::Check | OpClass::Repair) => unsupported,
        (
            FsKind::Other,
            OpClass::Check
            | OpClass::Repair
            | OpClass::Optimize
            | OpClass::Shrink
            | OpClass::Extend,
        ) => unsupported,
        _ => None,
    }
}

/// The combined cell: the most restrictive one; among refusals the first row wins.
#[must_use]
pub fn combined(op: OpClass, spot: &Spot<'_>, host: &HostFacts) -> Cell {
    if matches!(spot, Spot::Disk(_)) && !matches!(op, OpClass::Analyze | OpClass::Clone) {
        return Cell::Na;
    }
    if let Spot::Partition(_, part) = spot
        && op != OpClass::Analyze
        && (part.kind == PartKind::Extended
            || (part.kind == PartKind::Basic && part.volume.is_none() && host.volumes_incomplete))
    {
        // A Basic partition looks empty when its volume could not be read; never let that
        // missing data turn into permission.
        return Cell::No(Rule::Unsupported);
    }
    let mut cells: Vec<Cell> = rows(spot, host).into_iter().map(|r| cell(r, op)).collect();
    if let Spot::Partition(disk, part) = spot {
        cells.extend(fs_cell(op, disk, part));
    }
    if let Spot::Free(disk, _) = spot
        && op == OpClass::NewVolume
        && mbr_full(disk)
    {
        cells.push(Cell::No(Rule::MbrFull));
    }
    if matches!(op, OpClass::Shrink | OpClass::Extend) && low_battery(host) {
        cells.push(Cell::No(Rule::OnBattery));
    }
    let worst = cells.iter().map(|c| c.weight()).max().unwrap_or(0);
    cells
        .into_iter()
        .find(|c| c.weight() == worst)
        .unwrap_or(Cell::Yes)
}

/// An MBR disk with four partitions has no room for another.
#[must_use]
pub fn mbr_full(disk: &Disk) -> bool {
    disk.style == TableStyle::Mbr && disk.partitions.len() >= 4
}

/// On battery below 30 %.
#[must_use]
pub fn low_battery(host: &HostFacts) -> bool {
    host.battery.is_some_and(|b| b.on_battery && b.percent < 30)
}

/// The button for `op` shows at all on `spot` (blocked buttons show, disabled).
#[must_use]
pub fn applicable(op: OpClass, spot: &Spot<'_>, host: &HostFacts) -> bool {
    combined(op, spot, host) != Cell::Na
}

/// The volume should be repaired at the next restart rather than with a spot fix.
#[must_use]
pub fn repair_at_restart(spot: &Spot<'_>, host: &HostFacts) -> bool {
    combined(OpClass::Repair, spot, host) == Cell::AtRestart
}

/// What the table says about `op` on `spot`. The most restrictive rule wins.
#[must_use]
pub fn allowed(
    op: OpClass,
    spot: &Spot<'_>,
    host: &HostFacts,
    analysis: Option<&Analysis>,
) -> Allow {
    let name = match spot {
        Spot::Partition(_, part) => name_of(part),
        _ => String::new(),
    };
    match combined(op, spot, host) {
        Cell::No(rule) => Allow::No(block(rule, &name)),
        Cell::Na => Allow::No(block(Rule::Unsupported, "")),
        Cell::Typed => match spot {
            Spot::Partition(disk, part) => crate::plan::token_for(disk, part)
                .map_or_else(|| Allow::No(block(Rule::Unsupported, "")), Allow::Typed),
            _ => Allow::No(block(Rule::Unsupported, "")),
        },
        Cell::Bounded => match spot {
            Spot::Partition(disk, part) => match bounds(op, disk, part, host, analysis) {
                Ok((min, max, exact)) => Allow::Bounded { min, max, exact },
                Err(refusal) => Allow::No(refusal),
            },
            _ => Allow::No(block(Rule::Unsupported, "")),
        },
        Cell::Yes | Cell::AtRestart => Allow::Yes,
    }
}

#[path = "safety_bounds.rs"]
mod bounds_impl;
#[path = "safety_checks.rs"]
mod checks_impl;

pub use bounds_impl::{boot_min, bounds, no_room_text, out_of_bounds_text, used_of};
pub use checks_impl::checks;

/// Round up to a whole GiB.
const fn round_up_gib(bytes: u64) -> u64 {
    bytes.div_ceil(GIB) * GIB
}

/// The free extent that starts where `part` ends (within 1 MiB of alignment slack).
#[must_use]
pub fn gap_after(disk: &Disk, part: &Partition) -> Option<Extent> {
    let end = part.extent.end();
    disk.free
        .iter()
        .copied()
        .find(|gap| gap.offset >= end && gap.offset < end + MIB)
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "safety_tests_more.rs"]
mod tests_more;
