//! Parameter checks of a plan: labels, file systems, sizes, letters and modes. Part of
//! `plan`. Owner: D2. A failing parameter is a failing line in the checks list, so the
//! form stays open and the confirm button stays disabled.

use super::{MIB, MIN_PART};
use crate::model::{Disk, DiskSnapshot, Extent, Media, Partition};
use crate::model_ops::{Allow, Check, FsChoice, OpKind, OptimizeMode, RepairMode, Rule, Spot};
use crate::model_volume::{FsKind, HostFacts};
use crate::safety::{self, name_of, out_of_bounds_text};
use crate::safety_rules::{passed, reason};

const GIB: u64 = 1 << 30;
/// Largest volume the form offers FAT32 for.
pub const FAT32_MAX: u64 = 32 * GIB;
/// Characters no label may hold.
const FORBIDDEN: &[char] = &[
    '*', '?', '/', '\\', '|', '.', ',', ';', ':', '+', '=', '[', ']', '<', '>', '"',
];
/// Allocation units the Format form offers.
pub const UNITS: [u32; 5] = [4096, 8192, 16_384, 32_768, 65_536];

/// Longest label a file system takes.
#[must_use]
pub const fn label_limit(fs: FsKind) -> usize {
    match fs {
        FsKind::ExFat => 15,
        FsKind::Fat | FsKind::Fat32 => 11,
        _ => 32,
    }
}

/// Why `label` is not valid for a file system with `limit` characters, or `None`.
#[must_use]
pub fn label_problem(limit: usize, label: &str) -> Option<String> {
    if label.chars().count() > limit {
        return Some(format!("Labels hold at most {limit} characters here."));
    }
    label
        .chars()
        .find(|c| FORBIDDEN.contains(c) || c.is_control())
        .map(|c| format!("A label can't contain \u{201c}{c}\u{201d}."))
}

const fn fs_kind(choice: FsChoice) -> FsKind {
    match choice {
        FsChoice::Ntfs => FsKind::Ntfs,
        FsChoice::ExFat => FsKind::ExFat,
        FsChoice::Fat32 => FsKind::Fat32,
    }
}

/// Drive letters no volume in `snap` uses, from D to Z.
#[must_use]
pub fn free_letters(snap: &DiskSnapshot) -> Vec<char> {
    let used: Vec<char> = snap
        .disks
        .iter()
        .flat_map(|disk| &disk.partitions)
        .filter_map(|part| part.volume.as_ref())
        .flat_map(|volume| volume.letters.iter().map(char::to_ascii_uppercase))
        .collect();
    ('D'..='Z').filter(|l| !used.contains(l)).collect()
}

struct Lines<'a>(&'a mut Vec<Check>);

impl Lines<'_> {
    fn fail(&mut self, rule: Rule, text: impl Into<String>) {
        self.0.insert(
            0,
            Check {
                rule,
                ok: false,
                text: text.into(),
            },
        );
    }

    fn pass(&mut self, rule: Rule, text: &str) {
        self.0.push(Check {
            rule,
            ok: true,
            text: text.to_owned(),
        });
    }

    fn label(&mut self, limit: usize, label: &str) {
        match label_problem(limit, label) {
            Some(text) => self.fail(Rule::BadLabel, text),
            None => self.pass(Rule::BadLabel, passed(Rule::BadLabel)),
        }
    }

    fn fs(&mut self, fs: FsChoice, size: u64) {
        if fs == FsChoice::Fat32 && size > FAT32_MAX {
            self.fail(Rule::Unsupported, "FAT32 is offered only up to 32 GB.");
        }
    }

    fn letter(&mut self, snap: &DiskSnapshot, letter: Option<char>) {
        let Some(letter) = letter else { return };
        let upper = letter.to_ascii_uppercase();
        if !upper.is_ascii_uppercase() {
            self.fail(Rule::Unsupported, "Drive letters are A to Z.");
        } else if !free_letters(snap).contains(&upper) {
            self.fail(Rule::Unsupported, format!("{upper}: is already in use."));
        }
    }
}

/// Validate the parameters of `op` and return it normalized (sizes aligned to 1 MiB,
/// letters upper case, a new extent clamped to its gap).
pub(super) fn validate(
    op: &OpKind,
    snap: &DiskSnapshot,
    spot: &Spot<'_>,
    allow: &Allow,
    checks: &mut Vec<Check>,
) -> OpKind {
    let mut lines = Lines(checks);
    match (op, spot) {
        (OpKind::Repair { mode }, Spot::Partition(_, part)) => {
            let letter = part.volume.as_ref().and_then(|v| v.letters.first());
            if *mode == RepairMode::SpotFix && safety::repair_at_restart(spot, &snap.host) {
                let name = name_of(part);
                lines.fail(
                    Rule::InUse,
                    format!("Windows uses {name}; it is checked at the next restart instead."),
                );
            }
            if *mode == RepairMode::AtRestart && letter.is_none() {
                lines.fail(
                    Rule::Unsupported,
                    "A check at restart needs a drive letter.",
                );
            }
            op.clone()
        }
        (OpKind::Optimize { mode }, Spot::Partition(disk, part)) => {
            optimize(&mut lines, *mode, disk, part, &snap.host);
            op.clone()
        }
        (
            OpKind::Format {
                fs,
                label,
                quick,
                unit,
            },
            Spot::Partition(_, part),
        ) => {
            lines.fs(*fs, part.extent.size);
            lines.label(label_limit(fs_kind(*fs)), label);
            if unit.is_some_and(|u| !UNITS.contains(&u)) {
                lines.fail(Rule::Unsupported, "Pick an allocation unit from the list.");
            }
            if !quick && safety::low_battery(&snap.host) {
                lines.fail(Rule::OnBattery, reason(Rule::OnBattery));
            }
            op.clone()
        }
        (OpKind::NewVolume { .. }, Spot::Free(_, gap)) => new_volume(&mut lines, op, snap, *gap),
        (OpKind::Resize { new_size }, Spot::Partition(_, part)) => {
            let size = new_size / MIB * MIB;
            if let Allow::Bounded { min, max, exact } = allow {
                if size < *min || size > *max {
                    let text = out_of_bounds_text(&name_of(part), size, *min, *max, *exact);
                    lines.fail(Rule::OutOfBounds, text);
                } else {
                    lines.pass(Rule::OutOfBounds, passed(Rule::OutOfBounds));
                }
            }
            OpKind::Resize { new_size: size }
        }
        (OpKind::SetLetter { letter }, Spot::Partition(_, part)) => {
            let letter = letter.map(|l| l.to_ascii_uppercase());
            let current = part
                .volume
                .as_ref()
                .and_then(|v| v.letters.first().copied());
            if letter == current {
                lines.fail(Rule::Unsupported, "That is the letter it has now.");
            } else {
                lines.letter(snap, letter);
            }
            OpKind::SetLetter { letter }
        }
        (OpKind::SetLabel { label }, Spot::Partition(_, part)) => {
            let fs = part.volume.as_ref().map_or(FsKind::Ntfs, |v| v.fs);
            lines.label(label_limit(fs), label);
            op.clone()
        }
        _ => op.clone(),
    }
}

fn optimize(
    lines: &mut Lines<'_>,
    mode: OptimizeMode,
    disk: &Disk,
    part: &Partition,
    host: &HostFacts,
) {
    let fat = part
        .volume
        .as_ref()
        .is_some_and(|v| matches!(v.fs, FsKind::Fat | FsKind::Fat32 | FsKind::ExFat));
    let hdd = disk.seek_penalty == Some(true) || disk.media == Media::Hdd;
    match mode {
        OptimizeMode::Defrag if !hdd || fat || disk.removable => {
            lines.fail(
                Rule::Unsupported,
                "SSDs and removable drives are never defragmented.",
            );
        }
        OptimizeMode::Defrag if safety::low_battery(host) => {
            lines.fail(Rule::OnBattery, reason(Rule::OnBattery));
        }
        OptimizeMode::Retrim if !safety::trims(disk) => {
            lines.fail(Rule::Unsupported, "This drive doesn't take TRIM.");
        }
        OptimizeMode::Analyze if fat => {
            lines.fail(
                Rule::Unsupported,
                "FAT volumes are not analyzed; only TRIM runs.",
            );
        }
        _ => {}
    }
}

fn new_volume(lines: &mut Lines<'_>, op: &OpKind, snap: &DiskSnapshot, gap: Extent) -> OpKind {
    let OpKind::NewVolume {
        extent,
        fs,
        label,
        letter,
    } = op
    else {
        return op.clone();
    };
    let fitted = fit(*extent, gap);
    if fitted.size < MIN_PART {
        lines.fail(Rule::OutOfBounds, "A new volume needs at least 16 MB.");
    }
    lines.fs(*fs, fitted.size);
    lines.label(label_limit(fs_kind(*fs)), label);
    lines.letter(snap, *letter);
    OpKind::NewVolume {
        extent: fitted,
        fs: *fs,
        label: label.clone(),
        letter: letter.map(|l| l.to_ascii_uppercase()),
    }
}

/// `wanted` aligned to 1 MiB and clamped to `gap`.
#[must_use]
pub fn fit(wanted: Extent, gap: Extent) -> Extent {
    let start = wanted.offset.max(gap.offset).div_ceil(MIB) * MIB;
    let end = (wanted.end().min(gap.end()) / MIB * MIB).max(start);
    Extent::new(start, end - start)
}
