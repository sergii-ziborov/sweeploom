//! Reason texts and table rows for the safety rules. Owner: D2.
//!
//! The rule table of section 7.1 of the spec as data: one row per kind of spot, one cell
//! per operation class. `safety` decides which rows apply and combines their cells; the
//! most restrictive cell wins.

use crate::model_ops::{OpClass, Rule};

/// The kinds of spot that rows of the table describe. Several can apply at once
/// (C: is boot, app, profile and pagefile volume).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// EFI system partition.
    Efi,
    /// Microsoft reserved partition.
    Msr,
    /// Recovery or OEM partition.
    Recovery,
    /// The Windows volume.
    Boot,
    /// The volume SweepLoom runs from or keeps its data on.
    App,
    /// The user profile volume.
    Profile,
    /// A volume with a page file.
    Pagefile,
    /// A volume with the hibernation file.
    Hibernation,
    /// BitLocker locked.
    BitLockerLocked,
    /// BitLocker on, unlocked.
    BitLockerOn,
    /// A data volume on a fixed disk.
    DataFixed,
    /// A data volume on a removable disk.
    DataRemovable,
    /// A partition without a readable file system.
    Raw,
    /// A foreign file system on a disk the PC may boot from.
    ForeignSystem,
    /// A foreign file system on another disk.
    ForeignOther,
    /// Unallocated space.
    Unallocated,
    /// Dynamic disk, Storage Spaces or RAID.
    Managed,
    /// The disk is offline.
    Offline,
    /// The disk or volume is read-only.
    ReadOnly,
    /// Mac App Store edition.
    Store,
    /// Linux or macOS.
    NotWindows,
}

/// One cell of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    /// Allowed with an ordinary confirm.
    Yes,
    /// Repair allowed, but only as a check at the next restart.
    AtRestart,
    /// Allowed within bounds.
    Bounded,
    /// Allowed with the typed token.
    Typed,
    /// Not applicable: the button is hidden.
    Na,
    /// Blocked by a rule.
    No(Rule),
}

impl Cell {
    /// How restrictive the cell is; the highest wins when rows combine.
    #[must_use]
    pub const fn weight(self) -> u8 {
        match self {
            Self::Yes => 0,
            Self::AtRestart => 1,
            Self::Bounded => 2,
            Self::Typed => 3,
            Self::Na => 4,
            Self::No(_) => 5,
        }
    }
}

/// Columns of the table, in order.
pub const COLUMNS: [OpClass; 10] = [
    OpClass::Check,
    OpClass::Repair,
    OpClass::Optimize,
    OpClass::Format,
    OpClass::Delete,
    OpClass::NewVolume,
    OpClass::Shrink,
    OpClass::Extend,
    OpClass::Letter,
    OpClass::Label,
];

use self::Cell::{AtRestart as R, Bounded as B, Na, Typed as T, Yes as Y};

const fn all(rule: Rule) -> [Cell; 10] {
    [Cell::No(rule); 10]
}

const fn kind_row(rule: Rule) -> [Cell; 10] {
    let n = Cell::No(rule);
    [n, n, n, n, n, Na, n, n, n, n]
}

const fn host_row(rule: Rule) -> [Cell; 10] {
    let n = Cell::No(rule);
    [Y, R, Y, n, n, Na, B, B, n, Y]
}

const fn foreign_row(destroy: Cell) -> [Cell; 10] {
    let n = Cell::No(Rule::ForeignFs);
    [n, n, n, destroy, destroy, Na, n, n, n, n]
}

const DATA: [Cell; 10] = [Y, Y, Y, T, T, Na, B, B, Y, Y];

/// The table of section 7.1.
pub const TABLE: [(Row, [Cell; 10]); 21] = [
    (Row::Efi, kind_row(Rule::Efi)),
    (Row::Msr, kind_row(Rule::Msr)),
    (Row::Recovery, kind_row(Rule::Recovery)),
    (Row::Boot, host_row(Rule::Boot)),
    (Row::App, host_row(Rule::App)),
    (Row::Profile, host_row(Rule::Profile)),
    (Row::Pagefile, host_row(Rule::Pagefile)),
    (Row::Hibernation, host_row(Rule::Hibernation)),
    (Row::BitLockerLocked, kind_row(Rule::BitLockerLocked)),
    (Row::BitLockerOn, {
        let n = Cell::No(Rule::BitLockerOn);
        [Y, Y, Y, n, n, Na, B, B, Y, Y]
    }),
    (Row::DataFixed, DATA),
    (Row::DataRemovable, DATA),
    (Row::Raw, {
        let n = Cell::No(Rule::NoFileSystem);
        [n, n, n, T, T, Na, n, n, n, n]
    }),
    (
        Row::ForeignSystem,
        foreign_row(Cell::No(Rule::ForeignOnSystemDisk)),
    ),
    (Row::ForeignOther, foreign_row(T)),
    (Row::Unallocated, [Na, Na, Na, Na, Na, Y, Na, Na, Na, Na]),
    (Row::Managed, all(Rule::Managed)),
    (Row::Offline, all(Rule::Offline)),
    (Row::ReadOnly, all(Rule::ReadOnly)),
    (Row::Store, all(Rule::Store)),
    (Row::NotWindows, all(Rule::NotWindows)),
];

/// The cell of `row` for `op`. `Analyze` is not a column: it is allowed unless the
/// platform refuses.
#[must_use]
pub fn cell(row: Row, op: OpClass) -> Cell {
    let Some(column) = COLUMNS.iter().position(|c| *c == op) else {
        return match (row, op) {
            (Row::Store, _) => Cell::No(Rule::Store),
            (Row::NotWindows, _) => Cell::No(Rule::NotWindows),
            (Row::Managed, OpClass::Clone) => Cell::No(Rule::Managed),
            (Row::Offline, OpClass::Clone) => Cell::No(Rule::Offline),
            (Row::ReadOnly, OpClass::Clone) => Cell::No(Rule::ReadOnly),
            _ => Cell::Yes,
        };
    };
    TABLE
        .iter()
        .find(|(r, _)| *r == row)
        .map_or(Cell::Na, |(_, cells)| cells[column])
}

/// One sentence telling the user why `rule` refused.
#[must_use]
pub fn reason(rule: Rule) -> &'static str {
    match rule {
        Rule::Efi => "Your PC starts from this partition.",
        Rule::Msr => "Windows reserves this partition; it holds no files.",
        Rule::Recovery => "Windows needs this to repair itself.",
        Rule::Boot => "This is the Windows volume.",
        Rule::App => "SweepLoom runs from this volume.",
        Rule::Profile => "Your user folder is on this volume.",
        Rule::Pagefile => "Windows keeps its page file here.",
        Rule::Hibernation => "Windows keeps its hibernation file here.",
        Rule::BitLockerLocked => "Unlock the drive in File Explorer first.",
        Rule::BitLockerOn => "Turn BitLocker off for this drive in Windows first.",
        Rule::Managed => "Managed by Storage Spaces or a dynamic disk; use Windows tools.",
        Rule::Offline => "The disk is offline. Bring it online in Disk Management first.",
        Rule::ReadOnly => "The disk is read-only.",
        Rule::ForeignOnSystemDisk => {
            "This may be another operating system that your PC can start; removing it can leave the PC unable to boot."
        }
        Rule::ForeignFs => "Windows can't read this file system (Linux ext4 or similar).",
        Rule::NoFileSystem => "There is no file system on this partition.",
        Rule::MbrFull => "MBR disks hold at most four partitions.",
        Rule::NoAdjacentFree => "There is no free space right after this partition.",
        Rule::OutOfBounds => "The new size is outside what Windows supports right now.",
        Rule::LayoutChanged => "The disk layout changed; nothing was done.",
        Rule::InUse => "Close programs using the drive, then try again.",
        Rule::OnBattery => {
            "Plug in the charger first: a power cut during this would damage the volume."
        }
        Rule::Busy => "Another disk operation is running.",
        Rule::Store => "Partition changes are in the full open-source edition.",
        Rule::NotWindows => "Changing partitions is Windows-only in this version.",
        Rule::VirtualHost => "A virtual disk that is in use is stored on this volume.",
        Rule::BadLabel => "The label is not valid for this file system.",
        Rule::BadToken => "The typed text does not match.",
        Rule::Unsupported => "Not available for this selection.",
    }
}

/// The reason for `rule`, naming the volume where the sentence reads better with it.
#[must_use]
pub fn reason_for(rule: Rule, name: &str) -> String {
    match rule {
        Rule::Boot if !name.is_empty() => format!("{name} is the Windows volume."),
        Rule::InUse if !name.is_empty() => format!("Close programs using {name}, then try again."),
        Rule::NoAdjacentFree if !name.is_empty() => {
            format!("There is no free space right after {name}.")
        }
        _ => reason(rule).to_owned(),
    }
}

/// What a passing check says, for the dialog's checks list.
#[must_use]
pub fn passed(rule: Rule) -> &'static str {
    match rule {
        Rule::Boot => "Not the Windows volume",
        Rule::App => "SweepLoom doesn't run from it",
        Rule::Profile => "Not your profile",
        Rule::Pagefile => "No pagefile",
        Rule::Hibernation => "No hibernation file",
        Rule::BitLockerOn | Rule::BitLockerLocked => "BitLocker off",
        Rule::OnBattery => "Plugged in",
        Rule::Managed => "Basic disk",
        Rule::Offline => "Disk online",
        Rule::ReadOnly => "Writable",
        Rule::MbrFull => "Room in the partition table",
        Rule::BadLabel => "Label is valid",
        Rule::OutOfBounds => "New size is within bounds",
        Rule::NoAdjacentFree => "Free space right after it",
        _ => "Allowed",
    }
}

/// Sizes the way Windows shows them: binary units labelled KB, MB, GB, TB.
#[must_use]
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_windows() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(16 << 20), "16 MB");
        assert_eq!(size_text(263 << 30), "263 GB");
        assert_eq!(size_text(1536 << 20), "1.5 GB");
        assert_eq!(size_text(2 << 40), "2.0 TB");
    }

    #[test]
    fn every_rule_has_a_sentence_and_every_row_a_line() {
        for (row, cells) in TABLE {
            for cell in cells {
                if let Cell::No(rule) = cell {
                    assert!(reason(rule).ends_with('.'), "{row:?} {rule:?}");
                }
            }
        }
        assert_eq!(reason_for(Rule::Boot, "C:"), "C: is the Windows volume.");
        assert_eq!(cell(Row::Store, OpClass::Analyze), Cell::No(Rule::Store));
        assert_eq!(cell(Row::Boot, OpClass::Analyze), Cell::Yes);
    }
}
