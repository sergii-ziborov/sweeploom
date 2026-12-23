//! Drives tab: the detail card of the selected disk, partition or free area. Owner: D3.

use eframe::egui::{self, Align, Layout, RichText};
use sweeploom_disks::{BitLocker, Disk, Extent, FsKind, Media, PartKind, Partition, Spot};

use super::actions::{buttons, resolve};
use super::parts;
use crate::app::SweepLoomApp;
use crate::disks::Selection;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::{fixed_card, short_date, thousands};
use crate::theme::{self, Tone};
use crate::widgets::{self, fit::Tier};

/// Height of the detail card at a tier.
pub(super) const fn detail_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 156.0,
        Tier::Compact => 128.0,
        Tier::Tight => 104.0,
    }
}

fn used_text(volume: &sweeploom_disks::Volume) -> String {
    let used = volume.total.saturating_sub(volume.free);
    format!(
        "{} used \u{b7} {} free",
        crate::format::format_bytes(used),
        crate::format::format_bytes(volume.free)
    )
}

/// Pills of a partition: its role, file system, BitLocker and what lives on it.
fn partition_pills(part: &Partition) -> Vec<(String, Tone)> {
    let mut out = Vec::new();
    let volume = part.volume.as_ref();
    if volume.is_some_and(|v| v.flags.boot) {
        let word = match crate::os_words::CURRENT {
            crate::os_words::Os::Windows => "Windows",
            crate::os_words::Os::Mac => "System",
            crate::os_words::Os::Linux => "Root",
        };
        out.push((word.to_owned(), Tone::Info));
    } else {
        out.push((part.kind.label().to_owned(), Tone::Neutral));
    }
    let Some(volume) = volume else {
        return out;
    };
    let fs = match volume.fs {
        FsKind::Unreadable => "Unreadable".to_owned(),
        _ => volume.fs_name.clone(),
    };
    out.push((fs, Tone::Neutral));
    match volume.bitlocker {
        BitLocker::Off => out.push(("BitLocker off".to_owned(), Tone::Muted)),
        BitLocker::On => out.push(("BitLocker on".to_owned(), Tone::Caution)),
        BitLocker::Locked => out.push(("BitLocker locked".to_owned(), Tone::Warn)),
        BitLocker::Unknown => {}
    }
    let flags = &volume.flags;
    for (on, text) in [
        (flags.pagefile, "Pagefile"),
        (flags.hibernation, "Hibernation"),
        (flags.read_only, "Read-only"),
    ] {
        if on {
            out.push((text.to_owned(), Tone::Neutral));
        }
    }
    out
}

/// The second line: table, kind, where it starts, clusters and what lives on it.
fn caption_of(part: &Partition, disk: &Disk) -> String {
    let mut text = format!(
        "{} {} \u{b7} starts at {}",
        parts::style_name(disk),
        part.kind.label().to_lowercase(),
        crate::format::format_bytes(part.extent.offset)
    );
    if let Some(volume) = &part.volume {
        if volume.cluster > 0 {
            let unit = crate::format::format_bytes(u64::from(volume.cluster));
            text.push_str(&format!(" \u{b7} {unit} clusters"));
        }
        if volume.flags.app {
            text.push_str(" \u{b7} SweepLoom runs from here");
        } else if volume.flags.profile {
            text.push_str(" \u{b7} Your profile is here");
        }
    }
    text
}

/// HDD: fragmentation at the last optimize. SSD: TRIM and the last optimize.
fn upkeep_line(app: &SweepLoomApp, disk: &Disk, part: &Partition) -> Option<String> {
    let volume = part.volume.as_ref()?;
    let health = app.disks.data.health(&disk.id);
    let stats = health
        .and_then(|h| h.optimize.iter().find(|(id, _)| *id == volume.id))
        .map(|(_, stats)| stats);
    let last = stats.and_then(|s| s.last_run_ms).map(short_date);
    if disk.media == Media::Hdd || disk.seek_penalty == Some(true) {
        let Some(pct) = stats.and_then(|s| s.fragmentation_pct) else {
            return Some("Fragmentation not measured yet".to_owned());
        };
        let mut text = format!("Fragmentation {pct} %");
        if let Some(date) = last {
            text.push_str(&format!(" at last optimize ({date})"));
        }
        if let Some(files) = stats.and_then(|s| s.fragmented_files) {
            text.push_str(&format!(" \u{b7} {} fragmented files", thousands(files)));
        }
        return Some(text);
    }
    let trim = match health.and_then(|h| h.trim_enabled_os).or(disk.trim) {
        Some(true) => "TRIM on",
        Some(false) => "TRIM off",
        None => "TRIM unknown",
    };
    let mut text = format!("SSD \u{b7} {trim}");
    if let Some(date) = last {
        text.push_str(&format!(" \u{b7} optimized {date}"));
    }
    Some(text)
}

fn partition(ui: &mut egui::Ui, app: &SweepLoomApp, tier: Tier, disk: &Disk, part: &Partition) {
    let volume = part.volume.as_ref();
    let name = match volume.and_then(|v| v.letters.first()) {
        Some(letter) => format!("{letter}:"),
        None => part.kind.label().to_owned(),
    };
    let label = volume.map(|v| v.label.clone()).unwrap_or_default();
    let caption = caption_of(part, disk);
    widgets::row(ui, 24.0, |ui| {
        ui.label(RichText::new(name).strong().size(16.0))
            .on_hover_text(&caption);
        if !label.is_empty() {
            ui.label(RichText::new(&label).color(theme::muted(ui)));
        }
        for (text, tone) in partition_pills(part) {
            widgets::pill(ui, &text, tone);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = format!("Disk {} \u{b7} Part {}", disk.id.number, part.number);
            ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
        });
    });
    if tier == Tier::Roomy {
        widgets::caption(ui, caption);
    }
    if let PartKind::Foreign(_) = part.kind
        && cfg!(windows)
    {
        let note = "Windows can't read this file system (Linux ext4 or similar).";
        widgets::caption(ui, note);
    }
    let Some(volume) = volume.filter(|v| v.total > 0) else {
        return;
    };
    let used = volume.total.saturating_sub(volume.free) as f32 / volume.total as f32;
    widgets::row(ui, 18.0, |ui| {
        let width = (ui.available_width() - 190.0).max(80.0);
        widgets::meter(ui, used, theme::accent(), width, 8.0);
        widgets::caption(ui, used_text(volume));
    });
    if tier != Tier::Tight
        && let Some(line) = upkeep_line(app, disk, part)
    {
        widgets::caption(ui, line);
    }
}

fn free_extent(ui: &mut egui::Ui, disk: &Disk, extent: Extent) {
    widgets::row(ui, 24.0, |ui| {
        let size = crate::format::format_bytes(extent.size);
        let title = RichText::new(format!("Unallocated space \u{b7} {size}"));
        ui.label(title.strong().size(16.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = format!("Disk {}", disk.id.number);
            ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
        });
    });
    let at = crate::format::format_bytes(extent.offset);
    widgets::caption(
        ui,
        format!("Starts at {at}. A new volume can be made here."),
    );
}

fn whole_disk(ui: &mut egui::Ui, app: &SweepLoomApp, disk: &Disk) {
    widgets::row(ui, 24.0, |ui| {
        let title = RichText::new(format!("Disk {} \u{b7} {}", disk.id.number, disk.model));
        ui.label(title.strong().size(16.0));
        for (text, tone) in parts::pills(disk, Tier::Roomy) {
            widgets::pill(ui, &text, tone);
        }
    });
    let mut text = format!(
        "{} \u{b7} {} partitions \u{b7} {}-byte sectors",
        crate::format::format_bytes(disk.size),
        disk.partitions.len(),
        disk.sector
    );
    if let Some(serial) = &disk.serial {
        text.push_str(&format!(" \u{b7} serial {serial}"));
    }
    widgets::caption(ui, text);
    if let Some(health) = app.disks.data.health(&disk.id) {
        let reason = health.reasons.first().cloned().unwrap_or_default();
        widgets::caption(ui, format!("Health {:?}. {reason}", health.status));
    }
    widgets::caption(ui, "Select a partition to change it.");
}

/// The detail card for the current selection.
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    tier: Tier,
    selected: Option<&Selection>,
    acts: &mut Vec<Act>,
) {
    let size = egui::vec2(ui.available_width(), detail_height(tier));
    fixed_card(ui, size, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let spot = app
            .disks
            .data
            .snapshot()
            .zip(selected)
            .and_then(|(snapshot, selection)| resolve(snapshot, selection));
        let (Some(spot), Some(selection)) = (spot, selected) else {
            let note = "Select a drive or a free area to see what you can do with it.";
            widgets::caption(ui, note);
            return;
        };
        match spot {
            Spot::Disk(disk) => {
                whole_disk(ui, app, disk);
                buttons(ui, app, tier, selection, &spot, acts);
            }
            Spot::Free(disk, extent) => {
                free_extent(ui, disk, extent);
                buttons(ui, app, tier, selection, &spot, acts);
            }
            Spot::Partition(disk, part) => {
                partition(ui, app, tier, disk, part);
                buttons(ui, app, tier, selection, &spot, acts);
            }
        }
    });
}
