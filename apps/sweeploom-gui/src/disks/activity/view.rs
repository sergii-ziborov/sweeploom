//! The Activity page: states, tiers and the layout of toolbar, KPIs, chart and the bottom cards.
//!
//! Heights (Roomy / Compact / Tight): KPI row 76 / 64 / 56, chart card 228 / 176 / 136, the rest goes
//! to the bottom row, which is the page's trailing block: two cards (heatmap and detail) from 760 pt
//! wide, one card with a tab strip below that. Only the Apps list inside it scrolls.

use std::hash::Hash;

use eframe::egui::{self, Align, CornerRadius, Layout, Sense, StrokeKind, UiBuilder, Vec2, vec2};

use super::kpis::{self, Temp};
use super::recorder::State;
use super::series::{self, Kpis, Range, Row};
use super::state::Tab;
use super::timefmt::local_offset;
use super::{Pane, apps, chart, heat, lifecycle, space, temp, toolbar};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::{self, fit::Tier};

/// Width from which the bottom row is two cards.
const TWO_CARDS_W: f32 = 760.0;

/// Everything a pane needs about the picked disks and range, computed once a frame.
pub(super) struct Frame {
    pub tier: Tier,
    pub now: u32,
    pub offset: i64,
    pub range: Range,
    pub t0: u32,
    pub t1: u32,
    pub rows: Vec<Row>,
    pub kpis: Kpis,
    pub temp: Temp,
    /// "All disks", or the picked disk's name.
    pub title: String,
}

impl Frame {
    pub(super) fn new(app: &SweepLoomApp, tier: Tier) -> Self {
        let act = &app.disks.activity;
        let now = act.clock();
        let key = act
            .ui
            .disk
            .as_deref()
            .filter(|k| act.series.iter().any(|r| r.key == *k));
        let picked = series::pick(&act.series, key);
        let range = act.ui.range;
        let t1 = match (range, act.ui.day_end) {
            (Range::Day, Some(end)) => end,
            _ => now,
        };
        let t0 = t1.saturating_sub(range.span_s());
        let rows = series::rows(&picked, range, t0, t1);
        let hottest = series::hottest(&picked, now);
        let temp_ring = if range == Range::Week { 1 } else { 0 };
        let spark = hottest.map_or_else(Vec::new, |(_, r)| {
            let ring = if temp_ring == 1 { &r.hour } else { &r.minute };
            ring.since(t0)
                .filter(|p| p.temp_c != sweeploom_disks::activity::NO_TEMP)
                .map(|p| f32::from(p.temp_c))
                .collect()
        });
        Self {
            tier,
            now,
            offset: local_offset(now),
            range,
            t0,
            t1,
            kpis: series::kpis(&rows, range),
            temp: Temp {
                now: hottest.map(|(t, _)| t),
                disk: hottest
                    .filter(|_| picked.len() > 1)
                    .map_or_else(String::new, |(_, r)| super::api::label_of(app, r)),
                warn: hottest.and_then(|(_, r)| r.info.warn_c),
                crit: hottest.and_then(|(_, r)| r.info.crit_c),
                spark,
            },
            title: key
                .and_then(|k| picked.iter().find(|r| r.key == k))
                .map_or_else(|| "All disks".to_owned(), |r| super::api::label_of(app, r)),
            rows,
        }
    }
}

/// A rounded card of exactly `size` whose content is clipped to it.
pub(super) fn card(
    ui: &mut egui::Ui,
    id: impl Hash,
    size: Vec2,
    pad: Vec2,
    add: impl FnOnce(&mut egui::Ui),
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(pad);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(inner.expand(2.0).intersect(ui.clip_rect()));
    add(&mut child);
}

/// Height of the chart card.
const fn chart_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 228.0,
        Tier::Compact => 176.0,
        Tier::Tight => 136.0,
    }
}

/// The Activity tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let tier = widgets::fit::page_tier(ui.ctx());
    let act = &app.disks.activity;
    let has_points = act
        .series
        .iter()
        .any(|r| !r.fast.is_empty() || !r.minute.is_empty() || !r.hour.is_empty());
    match act.status.clone() {
        State::Failed(text) => {
            if message(ui, "Could not read disk counters", &text, true) {
                lifecycle::retry(&mut app.disks.activity);
            }
        }
        State::Off => {
            message(
                ui,
                "Windows disk counters are turned off",
                "Turn them on with \"diskperf -y\" in an administrator command prompt, then open this tab again.",
                false,
            );
        }
        State::Unavailable => {
            message(
                ui,
                "Disk activity is not available on this system.",
                "",
                false,
            );
        }
        State::Running if !has_points => {
            message(
                ui,
                "Collecting\u{2026}",
                "The first point appears in a second.",
                false,
            );
        }
        State::Running => page(app, ui, tier),
    }
}

/// A centered message in a card, with a Retry button when asked. True when Retry was clicked.
fn message(ui: &mut egui::Ui, title: &str, text: &str, retry: bool) -> bool {
    let mut clicked = false;
    let size = vec2(ui.available_width(), ui.available_height().min(260.0));
    card(ui, "disks-activity-message", size, vec2(24.0, 24.0), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(title).size(16.0).strong());
            if !text.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(text).color(theme::muted(ui)));
            }
            if retry {
                ui.add_space(10.0);
                clicked = widgets::button(ui, "Retry", true).clicked();
            }
        });
    });
    clicked
}

fn page(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    let frame = Frame::new(app, tier);
    let width = ui.available_width();
    let gap = if tier == Tier::Roomy { 12.0 } else { 8.0 };
    let store = crate::edition::STORE;
    let tiles = kpis::tiles(
        &frame.kpis,
        &frame.temp,
        frame.range,
        tier,
        width,
        (store, cfg!(target_os = "macos")),
    );
    ui.spacing_mut().item_spacing.y = 0.0;
    toolbar::draw(app, ui);
    ui.add_space(gap);
    kpis::draw(ui, &tiles, tier);
    ui.add_space(gap);
    let pad = vec2(10.0, 4.0);
    card(
        ui,
        "disks-activity-chart",
        vec2(width, chart_height(tier)),
        pad,
        |ui| {
            chart::draw(app, ui, &frame);
        },
    );
    ui.add_space(gap);
    widgets::fit::trailing(ui, 0.0, |ui, _| bottom(app, ui, &frame));
}

fn bottom(app: &mut SweepLoomApp, ui: &mut egui::Ui, frame: &Frame) {
    let size = ui.available_size();
    let pad = vec2(12.0, 8.0);
    if size.x >= TWO_CARDS_W {
        let gap = 8.0;
        let left = ((size.x - gap) * 0.56).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            card(ui, "disks-activity-heat", vec2(left, size.y), pad, |ui| {
                heat::draw(app, ui, frame);
            });
            card(
                ui,
                "disks-activity-detail",
                vec2(size.x - gap - left, size.y),
                pad,
                |ui| {
                    detail(app, ui, frame, false);
                },
            );
        });
    } else {
        card(ui, "disks-activity-one", size, pad, |ui| {
            detail(app, ui, frame, true)
        });
    }
}

/// The detail card: the pane strip, then the pane. With `one_card` the strip also holds the heatmap.
fn detail(app: &mut SweepLoomApp, ui: &mut egui::Ui, frame: &Frame, one_card: bool) {
    let ui_state = &mut app.disks.activity.ui;
    let mut tab = if one_card {
        ui_state.tight
    } else {
        Tab::Pane(ui_state.pane)
    };
    let mut options = vec![
        (Tab::Pane(Pane::Apps), "Apps"),
        (Tab::Pane(Pane::Temperature), "Temperature"),
        (Tab::Pane(Pane::Space), "Space"),
    ];
    if one_card {
        options.insert(0, (Tab::Heat, "Heatmap"));
    }
    if widgets::segmented(ui, &mut tab, &options) {
        ui_state.tight = tab;
        if let Tab::Pane(pane) = tab {
            ui_state.pane = pane;
        }
    }
    ui.add_space(6.0);
    match tab {
        Tab::Heat => heat::draw(app, ui, frame),
        Tab::Pane(Pane::Apps) => apps::draw(app, ui),
        Tab::Pane(Pane::Temperature) => temp::draw(app, ui, frame),
        Tab::Pane(Pane::Space) => space::draw(app, ui, frame),
    }
}

#[cfg(test)]
pub(super) fn tiles_for_tests(frame: &Frame, width: f32) -> Vec<kpis::Tile> {
    kpis::tiles(
        &frame.kpis,
        &frame.temp,
        frame.range,
        frame.tier,
        width,
        (false, false),
    )
}
