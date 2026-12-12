//! The dialog's checks list: every rule evaluated for an operation, passed or failed.
//! Part of `safety`. Owner: D2.

use super::{combined, fs_cell, low_battery, mbr_full, name_of, rows};
use crate::model_ops::{Check, OpClass, Rule, Spot};
use crate::model_volume::{BitLocker, HostFacts};
use crate::safety_rules::{Cell, Row, cell, passed, reason_for};

/// Host rules shown as passed lines for operations they can refuse.
const HOST_RULES: [(Row, Rule); 4] = [
    (Row::Boot, Rule::Boot),
    (Row::App, Rule::App),
    (Row::Profile, Rule::Profile),
    (Row::Pagefile, Rule::Pagefile),
];

fn line(rule: Rule, ok: bool, text: impl Into<String>) -> Check {
    Check {
        rule,
        ok,
        text: text.into(),
    }
}

/// Every rule that applies to `op` on `spot`, passing or failing, for the dialog's checks
/// list. Failing lines come first.
#[must_use]
pub fn checks(op: OpClass, spot: &Spot<'_>, host: &HostFacts) -> Vec<Check> {
    let name = match spot {
        Spot::Partition(_, part) => name_of(part),
        _ => String::new(),
    };
    let present = rows(spot, host);
    let mut failed: Vec<Check> = Vec::new();
    let mut fail = |rule: Rule| {
        if !failed.iter().any(|c| c.rule == rule) {
            failed.push(line(rule, false, reason_for(rule, &name)));
        }
    };
    for row in &present {
        if let Cell::No(rule) = cell(*row, op) {
            fail(rule);
        }
    }
    if let Spot::Partition(disk, part) = spot {
        if let Some(Cell::No(rule)) = fs_cell(op, disk, part) {
            fail(rule);
        }
        if part.kind == crate::model::PartKind::Extended && op != OpClass::Analyze {
            fail(Rule::Unsupported);
        }
    }
    if let Spot::Free(disk, _) = spot
        && op == OpClass::NewVolume
        && mbr_full(disk)
    {
        fail(Rule::MbrFull);
    }
    let battery_ops = [OpClass::Shrink, OpClass::Extend];
    if battery_ops.contains(&op) && low_battery(host) {
        fail(Rule::OnBattery);
    }
    if combined(op, spot, host) == Cell::Na {
        return failed;
    }
    let mut out = failed;
    out.extend(passes(op, spot, host, &present, &out));
    out
}

fn passes(
    op: OpClass,
    spot: &Spot<'_>,
    host: &HostFacts,
    present: &[Row],
    failed: &[Check],
) -> Vec<Check> {
    let mut out = Vec::new();
    let has_failed = |rule: Rule| failed.iter().any(|c| c.rule == rule);
    let destructive = matches!(
        op,
        OpClass::Format
            | OpClass::Delete
            | OpClass::Shrink
            | OpClass::Extend
            | OpClass::Letter
            | OpClass::Repair
    );
    if let Spot::Partition(_, part) = spot
        && let Some(volume) = &part.volume
    {
        if destructive {
            for (row, rule) in HOST_RULES {
                if !present.contains(&row) && !has_failed(rule) {
                    out.push(line(rule, true, passed(rule)));
                }
            }
        }
        let bitlocker = match volume.bitlocker {
            BitLocker::Off => Some("BitLocker off"),
            BitLocker::Unknown => Some("BitLocker is checked before running"),
            BitLocker::On if !has_failed(Rule::BitLockerOn) => Some("BitLocker on, unlocked"),
            _ => None,
        };
        if let Some(text) = bitlocker {
            out.push(line(Rule::BitLockerOn, true, text));
        }
    }
    let power_ops = [
        OpClass::Format,
        OpClass::Delete,
        OpClass::Shrink,
        OpClass::Extend,
        OpClass::Optimize,
        OpClass::NewVolume,
    ];
    if power_ops.contains(&op) && !has_failed(Rule::OnBattery) {
        let text = match host.battery {
            Some(battery) if battery.on_battery => format!("On battery, {} %", battery.percent),
            _ => passed(Rule::OnBattery).to_owned(),
        };
        out.push(line(Rule::OnBattery, true, text));
    }
    if let Spot::Free(disk, _) = spot
        && op == OpClass::NewVolume
        && !mbr_full(disk)
        && disk.style == crate::model::TableStyle::Mbr
    {
        out.push(line(Rule::MbrFull, true, passed(Rule::MbrFull)));
    }
    out
}
