//! Health tab: temperature, wear, counters, TRIM and optimize state. Owner: D3.
//!
//! One card per disk with a row of small tiles. Values over a threshold change tone; counters
//! that only the admin helper can read show a dash and say so on hover.

use eframe::egui::{self, Align, Align2, FontId, Layout, Rect, RichText, Sense, pos2, vec2};
use sweeploom_disks::{Disk, DiskHealth, HealthStatus, Media};

use crate::app::SweepLoomApp;
use crate::disks::colors;
use crate::disks::view_state::acts::{self, Act};
use crate::disks::view_state::{bus_label, fixed_card, long_date};
use crate::theme;
use crate::widgets;
use crate::widgets::fit::{self, Tier};

#[path = "health_tiles.rs"]
mod tiles_of;
use tiles_of::{Tile, tiles_for};

const fn card_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 172.0,
        Tier::Compact => 148.0,
        Tier::Tight => 136.0,
    }
}

const fn tile_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 64.0,
        Tier::Compact => 52.0,
        Tier::Tight => 48.0,
    }
}

pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut acts = Vec::new();
    draw(app, ui, &mut acts);
    acts::apply(app, ui.ctx(), acts);
}

fn draw(app: &SweepLoomApp, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let tier = fit::page_tier(ui.ctx());
    let Some(snapshot) = app.disks.data.snapshot() else {
        widgets::caption(ui, "Reading disks\u{2026}");
        return;
    };
    widgets::row(ui, 32.0, |ui| {
        if widgets::button(ui, "Refresh", true).clicked() {
            acts.push(Act::Refresh);
        }
        let note = "Read now \u{b7} USB bridges and SATA counters may require admin access";
        widgets::caption(ui, note);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let missing = snapshot.disks.iter().find(|d| {
                app.disks
                    .data
                    .health(&d.id)
                    .is_some_and(|h| h.nvme.is_none() && h.counters.is_none())
            });
            if let (false, Some(disk)) = (snapshot.elevated, missing)
                && widgets::button(ui, "Analyze as admin", true).clicked()
            {
                acts.push(Act::Analyze(disk.id.clone()));
            }
        });
    });
    ui.add_space(theme::SM);
    fit::trailing(ui, 0.0, |ui, _| {
        egui::ScrollArea::vertical()
            .id_salt("disks-health-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::SM;
                for disk in &snapshot.disks {
                    disk_card(ui, app, disk, tier, acts);
                }
                if snapshot.disks.is_empty() {
                    widgets::caption(ui, "No disks found.");
                }
            });
    });
}

fn disk_card(ui: &mut egui::Ui, app: &SweepLoomApp, disk: &Disk, tier: Tier, acts: &mut Vec<Act>) {
    let health = app.disks.data.health(&disk.id);
    let size = vec2(ui.available_width(), card_height(tier));
    fixed_card(ui, size, |ui| {
        title(ui, disk, health, acts);
        let Some(health) = health else {
            widgets::caption(ui, "This disk's health could not be read.");
            return;
        };
        ui.add_space(6.0);
        tiles(ui, &tiles_for(health, disk), tier);
        ui.add_space(6.0);
        footer(ui, disk, health);
    });
}

fn title(ui: &mut egui::Ui, disk: &Disk, health: Option<&DiskHealth>, acts: &mut Vec<Act>) {
    widgets::row(ui, 22.0, |ui| {
        let mut text = format!("{} \u{b7} {}", disk.model, bus_label(disk));
        if let Some(firmware) = &disk.firmware {
            text.push_str(&format!(" \u{b7} firmware {firmware}"));
        }
        ui.add(egui::Label::new(RichText::new(text).strong().size(14.0)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let status = health.map_or(HealthStatus::Unknown, |h| h.status);
            let pill = widgets::pill(ui, &format!("{status:?}"), colors::health_tone(status));
            if let Some(reason) = health.and_then(|h| h.reasons.first()) {
                pill.on_hover_text(reason);
            }
            if widgets::link_chip(ui, "Temperature history").clicked() {
                acts.push(Act::TemperatureHistory(disk.id.clone()));
            }
        });
    });
}

/// The tiles in a row; on a short page the ones that do not fit go behind a `+N` chip.
fn tiles(ui: &mut egui::Ui, items: &[Tile], tier: Tier) {
    let shown = if tier == Tier::Tight {
        items.len().min(4)
    } else {
        items.len()
    };
    let gap = theme::SM;
    let chip = if shown < items.len() { 36.0 } else { 0.0 };
    let (height, full) = (tile_height(tier), ui.available_width());
    let width = (full - chip - gap * shown.saturating_sub(1) as f32) / shown.max(1) as f32;
    let (row, _) = ui.allocate_exact_size(vec2(full, height), Sense::hover());
    for (index, item) in items.iter().take(shown).enumerate() {
        let x = row.left() + index as f32 * (width + gap);
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(width, height));
        paint_tile(ui, rect, item, tier == Tier::Roomy);
    }
    if shown < items.len() {
        let rest: Vec<String> = items[shown..]
            .iter()
            .map(|t| format!("{}  {}", t.label, t.value))
            .collect();
        let at = pos2(row.right() - chip + gap, row.top());
        let rect = Rect::from_min_size(at, vec2(chip - gap, height));
        ui.painter().rect_filled(rect, 6.0, theme::inset(ui));
        let text = format!("+{}", items.len() - shown);
        let font = FontId::proportional(13.0);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            theme::muted(ui),
        );
        ui.interact(rect, ui.id().with("health-more"), Sense::hover())
            .on_hover_text(rest.join("\n"));
    }
}

fn paint_tile(ui: &mut egui::Ui, rect: Rect, item: &Tile, sub: bool) {
    ui.painter().rect_filled(rect, 6.0, theme::inset(ui));
    let clip = ui.painter().with_clip_rect(rect.shrink(2.0));
    let (x, muted) = (rect.left() + 8.0, theme::muted(ui));
    let label = FontId::proportional(11.5);
    clip.text(
        pos2(x, rect.top() + 6.0),
        Align2::LEFT_TOP,
        item.label,
        label,
        muted,
    );
    let color = theme::tone(ui, item.tone);
    let value = FontId::proportional(17.0);
    clip.text(
        pos2(x, rect.top() + 21.0),
        Align2::LEFT_TOP,
        &item.value,
        value,
        color,
    );
    if sub && !item.sub.is_empty() {
        let font = FontId::proportional(11.0);
        clip.text(
            pos2(x, rect.top() + 43.0),
            Align2::LEFT_TOP,
            &item.sub,
            font,
            muted,
        );
    }
    let tip = if item.tip.is_empty() {
        format!("{}: {} {}", item.label, item.value, item.sub)
    } else {
        item.tip.clone()
    };
    let id = ui.id().with(("health-tile", item.label));
    ui.interact(rect, id, Sense::hover())
        .on_hover_text(tip.trim());
}

/// TRIM and the last optimize, in one line; the reasons replace it when the disk is not healthy.
fn footer(ui: &mut egui::Ui, disk: &Disk, health: &DiskHealth) {
    use crate::os_words::{CURRENT, Os};
    let trim = match health.trim_enabled_os.or(disk.trim) {
        Some(true) => "TRIM on",
        Some(false) => "TRIM off",
        None => "TRIM unknown",
    };
    // TRIM means nothing on a hard disk; the upkeep words name this OS only.
    let mut text = match (disk.media == Media::Hdd, CURRENT) {
        (true, _) => "Fragmentation matters on a hard disk".to_owned(),
        (false, Os::Windows) => format!("{trim} \u{b7} Windows trims this SSD weekly"),
        (false, Os::Mac) => format!("{trim} \u{b7} macOS trims this SSD"),
        (false, Os::Linux) => trim.to_owned(),
    };
    let last = health
        .optimize
        .iter()
        .filter_map(|(_, s)| s.last_run_ms)
        .max();
    if let Some(ms) = last {
        text.push_str(&format!(" \u{b7} last optimized {}", long_date(ms)));
    }
    if !health.reasons.is_empty() {
        text = health.reasons.join(" \u{b7} ");
    }
    widgets::caption(ui, text);
}
