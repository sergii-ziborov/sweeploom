//! Drives tab: one card per disk, with its partition bar. Owner: D3.

use eframe::egui::{self, Align, CornerRadius, Layout, RichText, Sense, StrokeKind, vec2};
use sweeploom_disks::{BarPart, Disk, DiskHealth, Extent, Media};

use super::actions;
use super::parts::{disk_tip, parts_of, pills, selection_for};
use crate::app::SweepLoomApp;
use crate::disks::bar::{self, BarOpts};
use crate::disks::colors;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::fixed_card_response;
use crate::disks::{DisksView, Selection, activity};
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme::{self, Tone};
use crate::widgets::{self, fit::Tier};

/// Height of a disk card at a tier: header, bar and (Roomy) the scale line.
pub(super) const fn card_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 130.0,
        Tier::Compact => 112.0,
        Tier::Tight => 92.0,
    }
}

const fn bar_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 48.0,
        Tier::Compact => 40.0,
        Tier::Tight => 36.0,
    }
}

/// The dot and words of a disk's health; a click opens the Health tab.
fn health_chip(ui: &mut egui::Ui, health: Option<&DiskHealth>, store: bool, acts: &mut Vec<Act>) {
    let (tone, word) = match health.map(|h| h.status) {
        Some(status) => (colors::health_tone(status), format!("{status:?}")),
        None => (Tone::Muted, "Not read".to_owned()),
    };
    let temp = health
        .and_then(|h| h.temperature_c)
        .map(|c| format!(" {c} \u{b0}C"))
        .unwrap_or_default();
    let text = format!("{word}{temp}");
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(text, font, theme::muted(ui));
    let size = vec2(galley.size().x + 18.0, 20.0);
    let sense = if store {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let color = theme::tone(ui, tone);
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 5.0, rect.center().y), 4.0, color);
    let at = egui::pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, theme::muted(ui));
    if let Some(reason) = health.and_then(|h| h.reasons.first()) {
        response.clone().on_hover_text(reason);
    }
    if !store && widgets::pointer(response).clicked() {
        acts.push(Act::Tab(DisksView::Health));
    }
}

fn header(ui: &mut egui::Ui, app: &SweepLoomApp, disk: &Disk, tier: Tier, acts: &mut Vec<Act>) {
    let health = app.disks.data.health(&disk.id);
    let store = crate::disks::view_state::store(app);
    widgets::row(ui, 24.0, |ui| {
        let glyph = if disk.removable {
            Glyph::Tab(TabGlyph::Archive)
        } else if disk.media == Media::Hdd {
            Glyph::Disk
        } else {
            Glyph::Volume
        };
        icons::show(ui, glyph, 16.0, theme::muted(ui));
        let title = RichText::new(format!("Disk {} \u{b7} {}", disk.id.number, disk.model))
            .strong()
            .size(14.0);
        let label = egui::Label::new(title).truncate().sense(Sense::click());
        let response = widgets::pointer(ui.add(label)).on_hover_text(disk_tip(disk));
        let selection = Selection::Disk(disk.id.clone());
        if response.clicked() || response.secondary_clicked() {
            acts.push(Act::Select(Some(selection.clone())));
        }
        response.context_menu(|ui| actions::menu(ui, app, disk, &selection, acts));
        for (text, tone) in pills(disk, tier) {
            widgets::pill(ui, &text, tone);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            health_chip(ui, health, store, acts);
            if tier != Tier::Tight && activity::available(app) {
                let (rect, _) = ui.allocate_exact_size(vec2(64.0, 18.0), Sense::hover());
                if activity::spark(ui, rect, app, &disk.id).clicked() {
                    acts.push(Act::ActivityFor(disk.id.clone()));
                }
            }
        });
    });
}

/// The scale line under the bar: round ticks with their sizes.
fn scale(ui: &mut egui::Ui, disk: &Disk) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let muted = theme::muted(ui);
    for (share, bytes) in bar::geom::ticks(disk.size, crate::format::UNIT.giga(), 5) {
        let x = rect.left() + share * width;
        ui.painter().vline(
            x,
            rect.top()..=rect.top() + 4.0,
            egui::Stroke::new(1.0_f32, muted),
        );
        let text = if bytes == 0 {
            "0".to_owned()
        } else {
            crate::format::format_bytes(bytes)
        };
        let galley = ui
            .painter()
            .layout_no_wrap(text, egui::FontId::proportional(11.0), muted);
        let at = egui::pos2(x.min(rect.right() - galley.size().x), rect.top() + 4.0);
        ui.painter().galley(at, galley, muted);
    }
}

fn bars(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    disk: &Disk,
    tier: Tier,
    selected: Option<&Selection>,
    acts: &mut Vec<Act>,
) {
    let extent =
        match selected {
            Some(
                Selection::Partition { disk: d, extent } | Selection::Free { disk: d, extent },
            ) if d.unique == disk.id.unique => Some(*extent),
            _ => None,
        };
    let parts = parts_of(disk);
    let opts = BarOpts {
        removable: disk.removable,
        ..BarOpts::default()
    };
    let mut menu = |ui: &mut egui::Ui, part: &BarPart| {
        if let Some(select) = selection_for(disk, part.extent) {
            actions::menu(ui, app, disk, &select, acts);
        }
    };
    let id = egui::Id::new(("disks-bar", &disk.id.unique));
    let out = bar::paint_bar_with(
        ui,
        id,
        &parts,
        bar_height(tier),
        extent,
        &opts,
        Some(&mut menu),
    );
    if let Some(found) = out.clicked.and_then(|extent| selection_for(disk, extent)) {
        acts.push(Act::Select(Some(found)));
    }
    if let Some(found) = out.secondary.and_then(|extent| selection_for(disk, extent)) {
        acts.push(Act::Select(Some(found)));
    }
    let volume = |extent: Extent| {
        let part = disk.partitions.iter().find(|part| part.extent == extent)?;
        Some(part.volume.as_ref()?.id.clone())
    };
    if let Some(id) = out.double.and_then(volume) {
        acts.push(Act::SpaceFor(id));
    }
}

/// One disk: header, partition bar and (Roomy) the scale line.
pub(super) fn disk_card(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    disk: &Disk,
    tier: Tier,
    selected: Option<&Selection>,
    acts: &mut Vec<Act>,
) {
    let size = vec2(ui.available_width(), card_height(tier));
    let whole = matches!(selected, Some(Selection::Disk(id)) if id.unique == disk.id.unique);
    let (rect, response) = fixed_card_response(ui, size, Sense::click(), |ui| {
        header(ui, app, disk, tier, acts);
        ui.add_space(if tier == Tier::Tight { 6.0 } else { theme::SM });
        if let Some(error) = &disk.error {
            widgets::caption(ui, format!("Partition table unreadable: {error}"));
            return;
        }
        bars(ui, app, disk, tier, selected, acts);
        if tier == Tier::Roomy {
            scale(ui, disk);
        }
    });
    let selection = Selection::Disk(disk.id.clone());
    if response.clicked() || response.secondary_clicked() {
        acts.push(Act::Select(Some(selection.clone())));
    }
    response.context_menu(|ui| actions::menu(ui, app, disk, &selection, acts));
    if whole {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS_LG),
            egui::Stroke::new(1.5_f32, theme::accent()),
            StrokeKind::Inside,
        );
    }
}
