//! The Apps pane: the 20 processes that moved the most data in the last minute, from the process
//! history's I/O rings. These are per process, not per drive: Windows counts every read and write an
//! app makes, cached ones included, and does not say which drive. Nothing here is stored.

use eframe::egui::{self, RichText, vec2};
use egui_extras::Column;
use sweeploom_core::ProcessKey;
use sweeploom_history::IoSample;

use super::kpis::rate;
use super::series::Range;
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::os_words::{CURRENT, Os};
use crate::theme;
use crate::widgets::{self, TABLE_ROW};

/// Rows shown.
const TOP: usize = 20;
/// Look back this far.
const WINDOW_MS: u64 = 60_000;
/// Size of the caption text.
const CAPTION_SIZE: f32 = 11.5;

/// One process of the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AppRow {
    pub key: ProcessKey,
    pub name: String,
    pub session: Option<&'static str>,
    /// Bytes per second over the window.
    pub rate: f64,
    /// Read plus write per sample, oldest first.
    pub spark: Vec<f32>,
}

/// Bytes per second moved by samples in the last [`WINDOW_MS`] before `now_ms`, or `None` for none.
/// The first sample's own interval is added to the span, since a sample holds what moved since the
/// one before it.
pub(super) fn window_rate(samples: &[IoSample], now_ms: u64) -> Option<f64> {
    let recent: Vec<&IoSample> = samples
        .iter()
        .filter(|s| now_ms.saturating_sub(s.at_unix_ms) <= WINDOW_MS)
        .collect();
    let (first, last) = (recent.first()?, recent.last()?);
    let total: u64 = recent.iter().map(|s| s.read.saturating_add(s.write)).sum();
    let span = last.at_unix_ms.saturating_sub(first.at_unix_ms) as f64;
    let step = if recent.len() > 1 {
        span / (recent.len() - 1) as f64
    } else {
        1000.0
    };
    let secs = ((span + step) / 1000.0).clamp(1.0, 60.0);
    Some(total as f64 / secs)
}

/// The top processes by I/O now, busiest first.
pub(super) fn rows(app: &SweepLoomApp, now_ms: u64) -> Vec<AppRow> {
    let Some(snapshot) = &app.snapshot else {
        return Vec::new();
    };
    let mut out: Vec<AppRow> = snapshot
        .processes
        .iter()
        .filter_map(|p| {
            let io = &app.history.get(p.key)?.io;
            let samples: Vec<IoSample> = io.iter().copied().collect();
            let rate = window_rate(&samples, now_ms).filter(|r| *r > 0.0)?;
            let tail = samples.len().saturating_sub(30);
            Some(AppRow {
                key: p.key,
                name: p.name.clone(),
                session: p
                    .session
                    .and_then(|id| app.sessions.iter().find(|s| s.id == id))
                    .map(|s| s.label()),
                rate,
                spark: samples[tail..]
                    .iter()
                    .map(|s| (s.read + s.write) as f32)
                    .collect(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.rate.total_cmp(&a.rate));
    out.truncate(TOP);
    out
}

/// What the footer says about the numbers, per platform and range.
pub(super) fn caption(os: Os, range: Range) -> String {
    let base = match os {
        Os::Windows => {
            "All drives. Windows counts every read and write an app makes, including \
cached reads; it does not say which drive."
        }
        Os::Linux => "All drives, storage-layer bytes.",
        Os::Mac => "All drives.",
    };
    if range == Range::Live {
        base.to_owned()
    } else {
        format!("{base} Last 60 s only: app history is not stored.")
    }
}

/// Draw the list and its caption in the rest of the card.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let act = &app.disks.activity;
    let (now_ms, range) = (u64::from(act.clock()) * 1000, act.ui.range);
    let list = rows(app, now_ms);
    // The caption wraps to two or three lines on a narrow card: measure it, so the list never runs
    // into it.
    let caption_text = caption(CURRENT, range);
    let caption_h = ui
        .painter()
        .layout(
            caption_text.clone(),
            egui::FontId::proportional(CAPTION_SIZE),
            egui::Color32::WHITE,
            ui.available_width(),
        )
        .size()
        .y
        + ui.spacing().item_spacing.y;
    let height = (ui.available_height() - caption_h).max(TABLE_ROW);
    let mut open = None;
    // A box of exactly `height`, clipped: the table's row spacing can never paint into the caption.
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_min_height(height);
            ui.set_max_height(height);
            let clip = ui.max_rect().intersect(ui.clip_rect());
            ui.set_clip_rect(clip);
            list_box(ui, &list, height, &mut open);
        },
    );
    ui.add(
        egui::Label::new(
            RichText::new(caption_text)
                .size(CAPTION_SIZE)
                .color(theme::muted(ui)),
        )
        .wrap(),
    );
    if let Some(key) = open {
        let from = Some(egui::Id::new("disks-activity-apps"));
        app.inspect
            .open(Subject::Process(key), InspectTab::Disk, from);
    }
}

fn list_box(ui: &mut egui::Ui, list: &[AppRow], height: f32, open: &mut Option<ProcessKey>) {
    if list.is_empty() {
        ui.add_sized(
            vec2(ui.available_width(), height),
            egui::Label::new(
                RichText::new("No app moved data in the last minute.").color(theme::muted(ui)),
            ),
        );
    } else {
        widgets::table(ui, "disks-activity-apps")
            .min_scrolled_height(0.0)
            .max_scroll_height(height)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().clip(true))
            .column(Column::exact(84.0))
            .column(Column::exact(52.0))
            .column(Column::exact(64.0))
            .body(|body| {
                body.rows(TABLE_ROW, list.len(), |mut row| {
                    let item = &list[row.index()];
                    row.col(|ui| name_cell(ui, item));
                    row.col(|ui| {
                        ui.label(RichText::new(rate(item.rate)).size(12.5));
                    });
                    row.col(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(48.0, 16.0), egui::Sense::hover());
                        let top = item.spark.iter().copied().fold(0.0_f32, f32::max);
                        widgets::paint_series(
                            ui,
                            rect,
                            &item.spark,
                            0.0,
                            top,
                            theme::series(ui, 0),
                        );
                    });
                    row.col(|ui| {
                        if widgets::link_chip(ui, "Inspect").clicked() {
                            *open = Some(item.key);
                        }
                    });
                    if widgets::pointer(row.response()).clicked() {
                        *open = Some(item.key);
                    }
                });
            });
    }
}

fn name_cell(ui: &mut egui::Ui, item: &AppRow) {
    let text = match item.session {
        Some(session) => format!("{} \u{b7} {session}", item.name),
        None => item.name.clone(),
    };
    ui.add(egui::Label::new(text).truncate().selectable(false));
}

#[cfg(test)]
#[path = "apps_tests.rs"]
mod tests;
