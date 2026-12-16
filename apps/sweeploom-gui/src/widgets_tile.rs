//! Metric tile for fitted pages: the same tile as `stat_tile`, drawn for a
//! fixed height. The parts are measured first, then `tile_plan` decides what
//! fits: label and value always, the supporting line and a chart when there
//! is room. The chart sits in its own rect at the bottom, so it never
//! overlaps the text.

use eframe::egui::{self, Rect, RichText, UiBuilder};

use super::tile_plan::{
    CHART_GAP, ChartKind, LABEL_H, SPACING, TileHeights, TilePlan, VizKind, plan,
};
use super::{StatTile, TileViz, Tone, card_box, meter, sparkline_max};
use crate::icons;
use crate::theme;

#[cfg(test)]
#[path = "widgets_tile_tests.rs"]
mod tests;

const VALUE_SIZE: f32 = 24.0;
const VALUE_TIGHT: f32 = 22.0;
const SUB_SIZE: f32 = 12.5;

/// Where each part of a tile sits. Tests read the rects.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct TileRects {
    pub label: Rect,
    pub value: Rect,
    pub sub: Option<Rect>,
    pub chart: Option<Rect>,
}

/// Draw `tile` in a card of `size`.
pub fn fit_tile(ui: &mut egui::Ui, tile: &StatTile, size: egui::Vec2) -> egui::Response {
    let (response, rects) = fit_tile_rects(ui, tile, size);
    if rects.sub.is_none() && !tile.sub.is_empty() {
        return response.on_hover_text(&tile.sub);
    }
    response
}

/// Draw `tile` and report where its parts went.
pub(crate) fn fit_tile_rects(
    ui: &mut egui::Ui,
    tile: &StatTile,
    size: egui::Vec2,
) -> (egui::Response, TileRects) {
    let mut rects = None;
    let response = card_box(ui, size, true, |ui| {
        rects = Some(paint(ui, tile));
    });
    let empty = Rect::from_min_size(response.rect.min, egui::Vec2::ZERO);
    let fallback = TileRects {
        label: empty,
        value: empty,
        sub: None,
        chart: None,
    };
    (response, rects.unwrap_or(fallback))
}

fn text_h(ui: &egui::Ui, size: f32) -> f32 {
    let font = egui::FontId::proportional(size);
    ui.painter()
        .layout_no_wrap("Ag".into(), font, egui::Color32::WHITE)
        .size()
        .y
}

pub(crate) fn viz_kind(viz: &TileViz) -> VizKind {
    match viz {
        TileViz::None => VizKind::None,
        TileViz::Meter(_) => VizKind::Meter,
        TileViz::Trend(..) => VizKind::Trend,
    }
}

fn paint(ui: &mut egui::Ui, tile: &StatTile) -> TileRects {
    let inner = ui.max_rect();
    let heights = TileHeights {
        value: text_h(ui, VALUE_SIZE),
        value_tight: text_h(ui, VALUE_TIGHT),
        sub: text_h(ui, SUB_SIZE),
    };
    let plan: TilePlan = plan(inner.height(), &heights, viz_kind(&tile.viz));
    let color = theme::tone(ui, tile.tone);
    let (size, vh, gap) = if plan.tight {
        (VALUE_TIGHT, heights.value_tight, SPACING)
    } else {
        (VALUE_SIZE, heights.value, CHART_GAP)
    };
    let strip = |top: f32, h: f32| {
        Rect::from_min_size(egui::pos2(inner.left(), top), egui::vec2(inner.width(), h))
    };
    let label = strip(inner.top(), LABEL_H);
    let value = strip(label.bottom() + SPACING + gap, vh);
    put(ui, label, |ui| label_row(ui, tile, !plan.tight));
    put(ui, value, |ui| {
        let text = RichText::new(&tile.value).size(size).strong().color(color);
        ui.add(egui::Label::new(text).selectable(false).truncate());
    });
    let sub = plan
        .show_sub
        .then(|| strip(value.bottom() + SPACING, heights.sub));
    if let Some(sub) = sub {
        put(ui, sub, |ui| sub_line(ui, &tile.sub));
    }
    let chart = chart_rect(inner, plan.chart);
    if let Some(chart) = chart {
        put(ui, chart, |ui| paint_chart(ui, tile, plan.chart));
    }
    TileRects {
        label,
        value,
        sub,
        chart,
    }
}

fn chart_rect(inner: Rect, chart: ChartKind) -> Option<Rect> {
    (chart != ChartKind::None).then(|| {
        Rect::from_min_max(
            egui::pos2(inner.left(), inner.bottom() - chart.height()),
            inner.right_bottom(),
        )
    })
}

fn put(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

pub(crate) fn sub_line(ui: &mut egui::Ui, sub: &str) {
    ui.add(
        egui::Label::new(RichText::new(sub).size(SUB_SIZE).color(theme::muted(ui)))
            .selectable(false)
            .truncate(),
    );
}

fn label_row(ui: &mut egui::Ui, tile: &StatTile, icon: bool) {
    super::row(ui, LABEL_H, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(icon) = tile.icon.filter(|_| icon) {
            icons::show(ui, icon, 14.0, theme::muted(ui));
        }
        ui.add(
            egui::Label::new(
                RichText::new(&tile.label)
                    .size(SUB_SIZE)
                    .color(theme::muted(ui)),
            )
            .selectable(false)
            .truncate(),
        );
    });
}

/// Draw the chart in the whole of `ui`'s rect: a sparkline when there is
/// room, otherwise a thin meter.
pub(crate) fn paint_chart(ui: &mut egui::Ui, tile: &StatTile, chart: ChartKind) {
    let width = ui.max_rect().width().max(24.0);
    let accent = if tile.tone == Tone::Neutral {
        theme::series(ui, 0)
    } else {
        theme::tone(ui, tile.tone)
    };
    match (&tile.viz, chart) {
        (_, ChartKind::None) | (TileViz::None, _) => {}
        (TileViz::Meter(fill), _) => meter(ui, *fill, accent, width, chart.height()),
        (TileViz::Trend(values, max), ChartKind::Spark(h)) => {
            sparkline_max(ui, values, egui::vec2(width, h), accent, *max);
        }
        (TileViz::Trend(values, max), ChartKind::Meter) => {
            let latest = values.last().copied().unwrap_or(0.0);
            meter(
                ui,
                latest / max.unwrap_or(100.0),
                accent,
                width,
                chart.height(),
            );
        }
    }
}
