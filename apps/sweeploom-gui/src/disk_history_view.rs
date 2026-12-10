//! Layout of History › Disk scans: saved scans on the left, the selected
//! measurement and the measurements table on the right, each scrolling inside.

use eframe::egui::{self, RichText};
use egui_extras::Column;

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::scan_history::{self, Source};
use crate::theme;
use crate::widgets::fit::{self, TABLE_HEAD};
use crate::widgets::{self, TABLE_ROW, TABLE_ROW_TALL};

const SCANS_W: f32 = 280.0; // Width of the saved scans column.
const DETAIL_H: f32 = 78.0; // Three lines of 18 in a 12 pt frame.

#[derive(Default)] // What a click asked for.
struct Picked {
    scan: Option<usize>,
    series: Option<(Source, std::path::PathBuf)>,
}

pub(super) fn layout(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let wide = ui.available_width() >= 760.0;
    let mut picked = Picked::default();
    fit::trailing(ui, 0.0, |ui, body| {
        let height = body + TABLE_HEAD;
        if wide {
            two_columns(app, ui, height, &mut picked);
        } else {
            one_column(app, ui, height, &mut picked);
        }
    });
    if let Some(index) = picked.scan {
        super::open_scan(app, index);
    }
    if picked.series.is_some() {
        app.disk_history_selected = picked.series;
    }
}

fn two_columns(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32, picked: &mut Picked) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::MD;
        let size = egui::vec2(SCANS_W, height);
        fit::card_fixed(ui, ui.id().with("disk-scans"), size, |ui| {
            picked.scan = scans(app, ui);
        });
        let size = egui::vec2(ui.available_width(), height);
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing.y = 0.0;
            detail(app, ui);
            ui.add_space(theme::SM);
            let body = (ui.available_height() - TABLE_HEAD).max(0.0);
            picked.series = measurements(app, ui, body);
        });
    });
}

fn one_column(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32, picked: &mut Picked) {
    let key = egui::Id::new("disk-history-view");
    let mut shown = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::row(ui, 28.0, |ui| {
        widgets::segmented(ui, &mut shown, &[(0, "Saved scans"), (1, "Measurements")]);
    });
    ui.data_mut(|data| data.insert_temp(key, shown));
    ui.add_space(theme::SM);
    let rest = height - 28.0 - theme::SM;
    if shown == 0 {
        let size = egui::vec2(ui.available_width(), rest);
        fit::card_fixed(ui, ui.id().with("disk-scans"), size, |ui| {
            picked.scan = scans(app, ui);
        });
    } else {
        detail(app, ui);
        ui.add_space(theme::SM);
        let body = (rest - DETAIL_H - theme::SM - TABLE_HEAD).max(0.0);
        picked.series = measurements(app, ui, body);
    }
}

/// Saved Explorer scans, newest first. A click opens the scan in Explorer.
fn scans(app: &SweepLoomApp, ui: &mut egui::Ui) -> Option<usize> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let count = app.scan_history.scans().len();
    widgets::row(ui, 20.0, |ui| {
        ui.label(RichText::new("Saved scans").size(15.5).strong());
        ui.label(RichText::new(count.to_string()).color(theme::muted(ui)));
    });
    ui.add_space(theme::SM);
    if count == 0 {
        widgets::caption(ui, "Complete a scan in Explorer to save its tree here.");
        return None;
    }
    let height = ui.available_height().max(0.0);
    let mut open = None;
    widgets::table(ui, "disk-scans-list")
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().clip(true))
        .body(|body| {
            body.rows(TABLE_ROW_TALL, count, |mut row| {
                let index = count - 1 - row.index();
                let Some(saved) = app.scan_history.scans().get(index) else {
                    return;
                };
                row.col(|ui| scan_cell(ui, saved));
                if widgets::pointer(row.response())
                    .on_hover_text("Open in Explorer")
                    .clicked()
                {
                    open = Some(index);
                }
            });
        });
    open
}

fn scan_cell(ui: &mut egui::Ui, saved: &scan_history::SavedScan) {
    let report = &saved.report;
    let partial = report.capped || report.errors > 0 || report.tree.incomplete;
    let title = format!(
        "{} · {}{}",
        scan_history::timestamp(saved.at),
        format_bytes(report.tree.disk_bytes()),
        if partial { " · partial" } else { "" }
    );
    widgets::two_line(
        ui,
        RichText::new(title).strong(),
        &crate::format::short_path(&report.root),
    );
}

/// The selected measurement in three lines, or a hint when none is chosen.
fn detail(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let selected = app
        .disk_history_selected
        .as_ref()
        .and_then(|(source, path)| {
            app.scan_history
                .get(*source, path)
                .map(|series| (*source, path, series))
        });
    widgets::panel_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_height(DETAIL_H - 24.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let Some((source, path, series)) = selected else {
            widgets::caption(ui, "Select a measurement below to see how it changed.");
            return;
        };
        let samples: Vec<f32> = series
            .points
            .iter()
            .filter(|p| p.usage.complete && p.basis == series.latest().basis)
            .map(|p| p.usage.bytes as f32)
            .collect();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let room = (ui.available_width() - 190.0).max(60.0);
                ui.set_width(room);
                widgets::row(ui, 18.0, |ui| {
                    let text = RichText::new(crate::format::short_path(path)).strong();
                    ui.add(egui::Label::new(text).truncate());
                });
                widgets::row(ui, 18.0, |ui| {
                    ui.label(source.label());
                    scan_history::trend(ui, &app.scan_history, source, path);
                });
                widgets::row(ui, 18.0, |ui| samples_line(ui, series));
            });
            if samples.len() > 1 {
                let color = theme::series(ui, 0);
                widgets::sparkline(ui, &samples, egui::vec2(170.0, 48.0), color);
            }
        });
    });
}

/// "7 measurements, Size on disk, last 2 h ago"; the full list is the tooltip.
fn samples_line(ui: &mut egui::Ui, series: &scan_history::Series) {
    let latest = series.latest();
    let text = format!(
        "{} measurements · {} · last {}",
        series.points.len(),
        latest.basis.label(),
        crate::format::ago(scan_history::now_ms(), latest.at)
    );
    let list: Vec<String> = series
        .points
        .iter()
        .rev()
        .map(|point| {
            format!(
                "{} · {}{}",
                scan_history::timestamp(point.at),
                format_bytes(point.usage.bytes),
                if point.usage.complete {
                    ""
                } else {
                    " · partial"
                }
            )
        })
        .collect();
    let label = RichText::new(text).size(12.5).color(theme::muted(ui));
    ui.add(egui::Label::new(label).truncate())
        .on_hover_text(list.join("\n"));
}

/// Every measured path, biggest changes first. Returns a clicked row.
fn measurements(
    app: &SweepLoomApp,
    ui: &mut egui::Ui,
    body: f32,
) -> Option<(Source, std::path::PathBuf)> {
    let filter = app.disk_history_filter.to_lowercase();
    let mut order: Vec<_> = app
        .scan_history
        .series()
        .iter()
        .filter(|series| {
            series
                .path
                .to_string_lossy()
                .to_lowercase()
                .contains(&filter)
                || series.source.label().to_lowercase().contains(&filter)
        })
        .collect();
    // The largest observed changes first, then the most recent measurements.
    order.sort_by_key(|series| {
        std::cmp::Reverse((
            series.delta().map_or(0, |(delta, _)| delta.unsigned_abs()),
            series.latest().at,
        ))
    });
    let mut selected = None;
    widgets::table(ui, "disk-history-grid")
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .min_scrolled_height(body)
        .max_scroll_height(body)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(170.0).clip(true))
        .column(Column::exact(120.0).clip(true))
        .column(Column::exact(96.0).clip(true))
        .column(Column::exact(96.0).clip(true))
        .column(Column::exact(100.0).clip(true))
        .header(30.0, |mut header| {
            for caption in ["Path / object", "Source", "Last size", "Change", "Measured"] {
                header.col(|ui| {
                    ui.strong(caption);
                });
            }
        })
        .body(|body| {
            body.rows(TABLE_ROW, order.len(), |mut row| {
                let series = order[row.index()];
                let point = series.latest();
                row.set_selected(
                    app.disk_history_selected
                        .as_ref()
                        .is_some_and(|(s, p)| *s == series.source && p == &series.path),
                );
                row.col(|ui| {
                    let shown = crate::format::tilde(&series.path, &app.locations.home);
                    ui.add(egui::Label::new(shown).truncate())
                        .on_hover_text(crate::format::short_path(&series.path));
                });
                row.col(|ui| {
                    ui.label(RichText::new(series.source.label()).color(theme::muted(ui)));
                });
                row.col(|ui| {
                    let text =
                        crate::format::format_bytes_bound(point.usage.bytes, point.usage.complete);
                    ui.label(text);
                });
                row.col(|ui| {
                    scan_history::trend(ui, &app.scan_history, series.source, &series.path);
                });
                row.col(|ui| {
                    let ago = crate::format::ago(scan_history::now_ms(), point.at);
                    ui.label(RichText::new(ago).color(theme::muted(ui)))
                        .on_hover_text(scan_history::timestamp(point.at));
                });
                if row.response().clicked() {
                    selected = Some((series.source, series.path.clone()));
                }
            });
        });
    selected
}
