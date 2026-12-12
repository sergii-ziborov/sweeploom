//! Drives tab: what a disk's bar is made of: segments, pills and selections. Owner: D3.

use sweeploom_disks::{BarPart, Disk, Extent, Managed, PartKind, TableStyle};

use crate::disks::Selection;
use crate::disks::view_state::bus_label;
use crate::theme::Tone;
use crate::widgets::fit::Tier;

/// Short name of a partition's kind for a bar segment.
pub(super) fn kind_name(kind: PartKind) -> &'static str {
    use sweeploom_disks::ForeignFs as F;
    match kind {
        PartKind::Efi => "EFI",
        PartKind::Msr => "MSR",
        PartKind::Recovery => "Recovery",
        PartKind::Basic => "Data",
        PartKind::Foreign(F::Linux) => "Linux",
        PartKind::Foreign(F::LinuxSwap) => "Linux swap",
        PartKind::Foreign(F::LinuxLvm) => "Linux LVM",
        PartKind::Foreign(F::Apple) => "Apple",
        PartKind::Foreign(F::Bsd) => "BSD",
        PartKind::Foreign(F::ChromeOs) => "ChromeOS",
        PartKind::Foreign(F::Other) => "Other OS",
        PartKind::Extended => "Extended",
        PartKind::LdmMetadata | PartKind::LdmData => "Dynamic",
        PartKind::StorageSpaces => "Storage Spaces",
        PartKind::Unknown => "Unknown",
    }
}

fn part_of(part: &sweeploom_disks::Partition) -> BarPart {
    let size = crate::format::format_bytes(part.extent.size);
    let volume = part.volume.as_ref();
    let title = match volume {
        Some(v) => {
            let name = match v.letters.first() {
                Some(letter) => format!("{letter}:"),
                None => "Volume".to_owned(),
            };
            let head = if v.label.is_empty() {
                name
            } else {
                format!("{name} {}", v.label)
            };
            let share = (v.total > 0)
                .then(|| 100.0 * (v.total - v.free.min(v.total)) as f64 / v.total as f64);
            match share {
                Some(pct) => format!("{head} \u{b7} {size} \u{b7} {pct:.0} %"),
                None => format!("{head} \u{b7} {size}"),
            }
        }
        None => format!("{} \u{b7} {size}", kind_name(part.kind)),
    };
    let used = match volume {
        Some(v) if v.total > 0 => {
            Some(((v.total - v.free.min(v.total)) as f32 / v.total as f32).clamp(0.0, 1.0))
        }
        _ if part.kind == PartKind::Unknown => Some(0.0),
        _ => None,
    };
    BarPart {
        extent: part.extent,
        kind: part.kind,
        title,
        used,
        changed: false,
        boot: volume.is_some_and(|v| v.flags.boot),
    }
}

/// The segments of a disk's bar: partitions and unallocated gaps, in disk order.
pub(super) fn parts_of(disk: &Disk) -> Vec<BarPart> {
    let mut parts: Vec<BarPart> = disk.partitions.iter().map(part_of).collect();
    parts.extend(disk.free.iter().map(|extent| BarPart {
        extent: *extent,
        kind: PartKind::Unknown,
        title: format!("{} unallocated", crate::format::format_bytes(extent.size)),
        used: None,
        changed: false,
        boot: false,
    }));
    parts.sort_by_key(|part| part.extent.offset);
    parts
}

/// GPT, MBR or No table.
pub(super) const fn style_name(disk: &Disk) -> &'static str {
    match disk.style {
        TableStyle::Gpt => "GPT",
        TableStyle::Mbr => "MBR",
        TableStyle::Raw => "No table",
    }
}

/// Pills of a disk: how it is attached, its table and its flags.
pub(super) fn pills(disk: &Disk, tier: Tier) -> Vec<(String, Tone)> {
    let mut out = vec![(bus_label(disk), Tone::Neutral)];
    if tier != Tier::Tight {
        out.push((style_name(disk).to_owned(), Tone::Neutral));
    }
    let flags = [
        (disk.system_disk, "System disk", Tone::Info),
        (disk.removable, "Removable", Tone::Neutral),
        (disk.read_only, "Read-only", Tone::Caution),
        (disk.offline, "Offline", Tone::Warn),
        (
            disk.managed == Some(Managed::Dynamic),
            "Dynamic",
            Tone::Caution,
        ),
        (
            disk.managed == Some(Managed::StorageSpaces),
            "Storage Spaces",
            Tone::Caution,
        ),
        (disk.managed == Some(Managed::Raid), "RAID", Tone::Caution),
    ];
    out.extend(
        flags
            .into_iter()
            .filter(|flag| flag.0)
            .map(|flag| (flag.1.to_owned(), flag.2)),
    );
    out
}

/// Everything the title tooltip knows about a disk.
pub(super) fn disk_tip(disk: &Disk) -> String {
    let mut text = format!(
        "{}\n{} \u{b7} {}-byte sectors",
        disk.model,
        crate::format::format_bytes(disk.size),
        disk.sector
    );
    if let Some(serial) = &disk.serial {
        text.push_str(&format!("\nSerial {serial}"));
    }
    if let Some(firmware) = &disk.firmware {
        text.push_str(&format!("\nFirmware {firmware}"));
    }
    text
}

/// The Selection that names `extent` on `disk`.
pub(super) fn selection_for(disk: &Disk, extent: Extent) -> Option<Selection> {
    if disk.partitions.iter().any(|part| part.extent == extent) {
        Some(Selection::Partition {
            disk: disk.id.clone(),
            extent,
        })
    } else if disk.free.contains(&extent) {
        Some(Selection::Free {
            disk: disk.id.clone(),
            extent,
        })
    } else {
        None
    }
}
