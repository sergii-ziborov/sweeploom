//! Metric tile for fitted pages: the same tile as `stat_tile`, drawn for a
//! fixed height. Taller tiles add the supporting line and a chart; the
//! shortest keep the label and the value and move the rest into a tooltip.

use eframe::egui::{self, RichText};

use super::{StatTile, Tone, TileViz, card_box, meter, sparkline_max};
use crate::icons;
use crate::theme;

/// Draw `tile` in a card of `size`.
pub fn fit_tile(ui: &mut egui::Ui, tile: &StatTile, size: egui::Vec2) -> egui::Response {
    let roomy = size.y >= 108.0;
    let tight = size.y < 90.0;
    let color = theme::tone(ui, tile.tone);
    let response = card_box(ui, size, true, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        label_row(ui, tile, !tight);
        ui.add_space(if tight { 2.0 } else { 4.0 });
        ui.add(
            egui::Label::new(
                RichText::new(&tile.value)
                    .size(if tight { 22.0 } else { 24.0 })
                    .strong()
                    .color(color),
            )
            .selectable(false)
            .truncate(),
        );
        if !tight {
            ui.add(
                egui::Label::new(RichText::new(&tile.sub).size(12.5).color(theme::muted(ui)))
                    .selectable(false)
                    .truncate(),
            );
            chart(ui, tile, roomy, color);
        }
    });
    if tight && !tile.sub.is_empty() {
        return response.on_hover_text(&tile.sub);
    }
    response
}

fn label_row(ui: &mut egui::Ui, tile: &StatTile, icon: bool) {
    super::row(ui, 16.0, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(icon) = tile.icon.filter(|_| icon) {
            icons::show(ui, icon, 14.0, theme::muted(ui));
        }
        ui.add(
            egui::Label::new(
                RichText::new(&tile.label)
                    .size(12.5)
                    .color(theme::muted(ui)),
            )
            .selectable(false)
            .truncate(),
        );
    });
}

/// The chart sits at the bottom of the card: a sparkline when there is room,
/// otherwise a thin meter.
fn chart(ui: &mut egui::Ui, tile: &StatTile, roomy: bool, color: egui::Color32) {
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        let width = ui.available_width().max(24.0);
        let accent = if tile.tone == Tone::Neutral {
            theme::series(ui, 0)
        } else {
            color
        };
        match &tile.viz {
            TileViz::None => {}
            TileViz::Meter(fill) => meter(ui, *fill, accent, width, 6.0),
            TileViz::Trend(values, max) if roomy => {
                sparkline_max(ui, values, egui::vec2(width, 20.0), accent, *max);
            }
            TileViz::Trend(values, max) => {
                let latest = values.last().copied().unwrap_or(0.0);
                meter(ui, latest / max.unwrap_or(100.0), accent, width, 6.0);
            }
        }
    });
}
