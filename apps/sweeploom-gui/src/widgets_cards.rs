//! Metric cards and stat tiles.

use eframe::egui::{self, CornerRadius, RichText, Sense};

use super::Tone;
use super::tile::{paint_chart, viz_kind};
use super::tile_plan::{ChartKind, chart_for};
use crate::icons::{self, Glyph};
use crate::nav::Dest;
use crate::theme;

/// Small chart under a tile's number.
#[derive(Clone, Debug, Default)]
pub enum TileViz {
    /// Text only.
    #[default]
    None,
    /// 0–1 ratio bar.
    Meter(f32),
    /// Observed series with a fixed top (e.g. 100 for percent).
    Trend(Vec<f32>, Option<f32>),
}

/// One stat tile: caption, big number, supporting line, optional chart.
#[derive(Clone, Debug)]
pub struct StatTile {
    /// Optional stroke icon before the caption.
    pub icon: Option<Glyph>,
    /// Short caption.
    pub label: String,
    /// Primary value.
    pub value: String,
    /// Supporting line.
    pub sub: String,
    /// Value coloring.
    pub tone: Tone,
    /// Chart under the number.
    pub viz: TileViz,
}

/// One overview metric that opens a screen.
pub struct Metric {
    /// Tile contents.
    pub tile: StatTile,
    /// Screen opened when the card is clicked.
    pub open: Dest,
}

/// Lay out equal tiles in as many columns as fit. Returns the clicked index.
pub fn tile_grid<T>(
    ui: &mut egui::Ui,
    items: &[T],
    min_width: f32,
    height: f32,
    mut draw: impl FnMut(&mut egui::Ui, &T, egui::Vec2) -> egui::Response,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let gap = theme::MD;
    let width = ui.available_width();
    let fit = (((width + gap) / (min_width + gap)).floor() as usize).max(1);
    let cols = fit.min(items.len());
    let tile_w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
    let mut clicked = None;
    for (row, chunk) in items.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (offset, item) in chunk.iter().enumerate() {
                if draw(ui, item, egui::vec2(tile_w, height)).clicked() {
                    clicked = Some(row * cols + offset);
                }
            }
        });
        ui.add_space(gap);
    }
    clicked
}

/// Static stat tiles (no navigation).
pub fn stat_row(ui: &mut egui::Ui, tiles: &[StatTile], min_width: f32) {
    let height = if tiles.iter().any(|t| !matches!(t.viz, TileViz::None)) {
        126.0
    } else {
        96.0
    };
    let _ = tile_grid(ui, tiles, min_width, height, |ui, tile, size| {
        stat_tile(ui, tile, size, false)
    });
}

/// Draw one tile in a fixed-size card.
pub fn stat_tile(
    ui: &mut egui::Ui,
    tile: &StatTile,
    size: egui::Vec2,
    click: bool,
) -> egui::Response {
    let color = theme::tone(ui, tile.tone);
    card_box(ui, size, click, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(icon) = tile.icon {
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
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(RichText::new(&tile.value).size(24.0).strong().color(color))
                .selectable(false)
                .truncate(),
        );
        ui.add(
            egui::Label::new(RichText::new(&tile.sub).size(12.5).color(theme::muted(ui)))
                .selectable(false)
                .truncate(),
        );
        // The chart gets its own rect at the bottom, and only if it fits
        // under the text.
        let inner = ui.max_rect();
        let room = inner.bottom() - ui.cursor().top();
        let chart = chart_for(room, viz_kind(&tile.viz));
        if chart != ChartKind::None {
            let top = inner.bottom() - chart.height();
            let rect =
                egui::Rect::from_min_max(egui::pos2(inner.left(), top), inner.right_bottom());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                paint_chart(ui, tile, chart);
            });
        }
    })
}

/// Fixed-size card. `click` makes the whole card a button.
pub fn card_box(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    click: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let sense = if click {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(egui::vec2(theme::LG, 14.0));
    // A detached child: content never moves the parent's cursor past `size`.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(inner.expand(4.0).intersect(ui.clip_rect()));
    add_contents(&mut child);
    response
}
