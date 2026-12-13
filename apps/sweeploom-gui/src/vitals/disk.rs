//! Disk modal: Volumes (free space now, 30 days of used space and a fill forecast) and the tab
//! dispatch. Activity, Locations and Reclaim live in their own files.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};

use super::bodies::Head;
use super::kit::{self, GAP};
use super::{Tab, disk_activity, places, reclaim};
use crate::app::SweepLoomApp;
use crate::disks::activity;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::theme::{self, Tone};
use crate::widgets::{self, Segment};

/// Under this much free space a volume is a warning.
pub(crate) const LOW: u64 = 8 * 1024 * 1024 * 1024;

/// The volume holding the home folder, else the first one.
pub(crate) fn home_volume(app: &SweepLoomApp) -> Option<&(PathBuf, u64, u64)> {
    app.volumes
        .iter()
        .filter(|(mount, ..)| app.locations.home.starts_with(mount))
        .max_by_key(|(mount, ..)| mount.as_os_str().len())
        .or_else(|| app.volumes.first())
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let (value, subtitle, tone) = match home_volume(app) {
        Some((mount, total, free)) => (
            format!("{} free", format_bytes(*free)),
            format!(
                "{} of {} free on {} · {} volume{}",
                format_bytes(*free),
                format_bytes(*total),
                crate::format::short_path(mount),
                app.volumes.len(),
                if app.volumes.len() == 1 { "" } else { "s" }
            ),
            if *free < LOW {
                Tone::Warn
            } else {
                Tone::Neutral
            },
        ),
        None => (
            "—".into(),
            "No volume information yet".into(),
            Tone::Neutral,
        ),
    };
    Head {
        glyph: Glyph::Volume,
        subtitle,
        value,
        tone,
    }
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, tab: Tab) {
    match tab {
        Tab::Activity => disk_activity::activity(app, ui),
        Tab::Locations => places::locations(app, ui),
        Tab::Reclaim => reclaim::reclaim(app, ui),
        _ => volumes(app, ui),
    }
}

/// Days until full at the trend of `series` (`(time, used, total)`), when it is growing and at
/// least a day of history exists.
pub(crate) fn forecast_days(series: &[(f64, u64, u64)]) -> Option<f64> {
    let (first, last) = (series.first()?, series.last()?);
    let hours = (last.0 - first.0) / 3600.0;
    if hours < 24.0 || last.1 <= first.1 {
        return None;
    }
    let per_s = (last.1 - first.1) as f64 / (last.0 - first.0);
    Some(last.2.saturating_sub(last.1) as f64 / per_s / 86_400.0)
}

/// The forecast caption of a volume.
pub(crate) fn forecast_text(series: &[(f64, u64, u64)]) -> String {
    match forecast_days(series) {
        Some(d) if d < 365.0 => format!("full in about {d:.0} days"),
        Some(_) => "growing slowly".to_owned(),
        None if series.len() > 1 => "steady".to_owned(),
        None => "history builds hourly".to_owned(),
    }
}

fn volumes(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut refresh = false;
    let age = app
        .volumes_live
        .updated_at()
        .map(|at| at.elapsed().as_secs());
    widgets::row(ui, 24.0, |ui| {
        widgets::caption(
            ui,
            format!(
                "Free space per volume · your files first · {}",
                age.map_or("waiting for the first refresh".into(), |s| format!(
                    "updated {s} s ago"
                ))
            ),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            refresh = widgets::link_chip(ui, "Refresh").clicked();
        });
    });
    if refresh {
        app.volumes_live.force();
    }
    ui.add_space(GAP);
    let home = home_volume(app).map(|v| v.0.clone());
    let mut list = app.volumes.clone();
    list.sort_by_key(|(mount, ..)| Some(mount) != home.as_ref());
    let review = crate::screens::review_bytes(app).map_or(0, |(b, _)| b);
    let rows: Vec<_> = list
        .iter()
        .map(|(mount, total, free)| {
            let mine = Some(mount) == home.as_ref();
            let series = activity::volume_series(app, mount, 30);
            (
                mount.clone(),
                *total,
                *free,
                if mine { review } else { 0 },
                mine,
                series,
            )
        })
        .collect();
    if rows.is_empty() {
        kit::empty(ui, "No volumes reported yet.");
        return;
    }
    // The trailing list: a one-column table, so it scrolls inside itself.
    super::rows::trailing(ui, |ui, body| {
        widgets::table(ui, "vitals-disk-volumes")
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .column(egui_extras::Column::remainder().clip(true))
            .body(|table| {
                table.rows(56.0, rows.len(), |mut row| {
                    let Some((mount, total, free, output, mine, series)) = rows.get(row.index())
                    else {
                        return;
                    };
                    row.col(|ui| volume_row(ui, mount, (*total, *free, *output), *mine, series));
                });
            });
    });
}

fn usage_bar(ui: &mut egui::Ui, total: u64, free: u64, output: u64) {
    let used = total.saturating_sub(free);
    let segs = [
        Segment {
            label: "Used".into(),
            value: used.saturating_sub(output) as f64,
            detail: format_bytes(used),
            color: theme::series(ui, 0),
        },
        Segment {
            label: "Project output".into(),
            value: output.min(used) as f64,
            detail: format_bytes(output),
            color: theme::series(ui, 1),
        },
        Segment {
            label: "Free".into(),
            value: free as f64,
            detail: format_bytes(free),
            color: theme::inset(ui),
        },
    ];
    widgets::segment_bar(ui, &segs, 8.0);
}

/// One volume: name, usage bar, free space, a 30-day spark of used bytes and the forecast.
fn volume_row(
    ui: &mut egui::Ui,
    mount: &Path,
    (total, free, output): (u64, u64, u64),
    mine: bool,
    series: &[(f64, u64, u64)],
) {
    ui.horizontal(|ui| {
        ui.set_height(52.0);
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 220.0).max(160.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::format::short_path(mount)).strong());
                if mine {
                    widgets::pill(ui, "Your files", Tone::Info);
                }
            });
            usage_bar(ui, total, free, output);
        });
        ui.vertical(|ui| {
            let tone = if free < LOW { Tone::Warn } else { Tone::Neutral };
            let text = format!("{} free of {}", format_bytes(free), format_bytes(total));
            ui.label(RichText::new(text).color(theme::tone(ui, tone)))
                .on_hover_text("Free space now; refreshed every few seconds while this modal is open.");
            let points: Vec<f32> = series.iter().map(|p| p.1 as f32).collect();
            ui.horizontal(|ui| {
                widgets::sparkline(ui, &points, egui::vec2(72.0, 18.0), theme::series(ui, 0));
                widgets::caption(ui, forecast_text(series)).on_hover_text(
                    "A straight-line estimate from the last 30 days; cleanup or new installs change it.",
                );
            });
        });
    });
}
