//! Whole-disk clone destination policy, shared by plans, forms and the helper.

use crate::model::{Bus, Disk, DiskSnapshot};
use crate::model_ops::{Block, Rule};

fn refusal(rule: Rule, text: impl Into<String>) -> Block {
    Block {
        rule,
        text: text.into(),
    }
}

/// Why `destination` cannot receive a byte-for-byte copy of `source`.
#[must_use]
pub fn destination_block(source: &Disk, destination: &Disk) -> Option<Block> {
    let name = format!("Disk {}", destination.id.number);
    if source.id == destination.id {
        return Some(refusal(
            Rule::LayoutChanged,
            "Choose a different destination disk; nothing was done.",
        ));
    }
    if destination.size < source.size {
        return Some(refusal(
            Rule::OutOfBounds,
            format!("{name} is smaller than the source disk."),
        ));
    }
    if destination.system_disk {
        return Some(refusal(
            Rule::Boot,
            format!("{name} is a system disk and cannot be overwritten."),
        ));
    }
    if destination.offline {
        return Some(refusal(
            Rule::Offline,
            format!("{name} is offline. Bring it online first."),
        ));
    }
    if destination.read_only {
        return Some(refusal(Rule::ReadOnly, format!("{name} is read-only.")));
    }
    if destination.managed.is_some() {
        return Some(refusal(
            Rule::Managed,
            format!("{name} is managed by Windows storage or RAID."),
        ));
    }
    if destination.bus == Bus::Virtual {
        return Some(refusal(
            Rule::Unsupported,
            format!("{name} is a virtual disk; choose a physical disk."),
        ));
    }
    None
}

/// Physical disks that can safely be offered as clone destinations.
#[must_use]
pub fn destinations(snapshot: &DiskSnapshot, source: &Disk) -> Vec<Disk> {
    snapshot
        .disks
        .iter()
        .filter(|disk| destination_block(source, disk).is_none())
        .cloned()
        .collect()
}
