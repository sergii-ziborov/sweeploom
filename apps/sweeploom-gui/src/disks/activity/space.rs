//! The Space pane: used bytes of each volume of the picked disk over 90 days, a thin line for its
//! size, a mark on every day an Explorer scan measured its root, and a dashed forecast when
//! `forecast` allows one.

use eframe::egui::{self, RichText, vec2};

use super::api::disk_of;
use super::forecast::{self, Forecast};
use super::series::Rings;
use super::timefmt::offset_now;
use super::view::Frame;
use super::volumes::same_mount;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets::series::{Line, Style, TimeChart, Unit, time_chart};

const DAYS: u32 = 90;
/// The forecast line is drawn this far past now at most.
const AHEAD_S: f64 = 30.0 * 86_400.0;

/// "C:" for `C:\`.
pub(super) fn short(mount: &str) -> String {
    let trimmed = mount.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        mount.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The mounts to offer: those of the picked disk when the snapshot knows them, else every volume.
pub(super) fn mounts(app: &SweepLoomApp, rings: Option<&Rings>) -> Vec<String> {
    let all: Vec<String> = app
        .disks
        .activity
        .volumes
        .iter()
        .map(|v| v.mount.clone())
        .collect();
    let Some(disk) = rings.and_then(|r| disk_of(app, r)) else {
        return all;
    };
    let own: Vec<String> = disk
        .partitions
        .iter()
        .filter_map(|p| p.volume.as_ref())
        .flat_map(|v| {
            v.letters.iter().map(|c| format!("{c}:\\")).chain(
                v.mount_points
                    .iter()
                    .map(|m| m.to_string_lossy().into_owned()),
            )
        })
        .collect();
    let found: Vec<String> = all
        .iter()
        .filter(|m| own.iter().any(|o| same_mount(m, o)))
        .cloned()
        .collect();
    if found.is_empty() { all } else { found }
}

/// Scan marks `(unix seconds, "612 GB")` of the volume rooted at `mount`.
pub(super) fn scan_marks(app: &SweepLoomApp, mount: &str, t0: f64) -> Vec<(f64, String)> {
    let real = app.scan_history.scans().iter().filter_map(|scan| {
        let root = scan.report.root.to_string_lossy();
        let bytes = scan.report.tree.disk_bytes();
        same_mount(&root, mount).then_some((scan.at as f64 / 1000.0, bytes))
    });
    let fake = app
        .disks
        .activity
        .fake_scans
        .iter()
        .filter(|(m, ..)| same_mount(m, mount))
        .map(|(_, at, bytes)| (*at as f64 / 1000.0, *bytes));
    real.chain(fake)
        .filter(|(t, _)| *t >= t0)
        .map(|(t, bytes)| (t, format_bytes(bytes)))
        .collect()
}

/// The dashed line from the last point towards the fill date, at most 30 days ahead.
pub(super) fn extension(
    last: (f64, u64),
    forecast: &Forecast,
    now: f64,
) -> Vec<(f64, Option<f32>)> {
    let end = forecast.full_at.min(now + AHEAD_S);
    let per_s = forecast.per_day / 86_400.0;
    vec![
        (last.0, Some(last.1 as f32)),
        (end, Some((last.1 as f64 + per_s * (end - last.0)) as f32)),
    ]
}

/// Draw the pane.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, f: &Frame) {
    let act = &app.disks.activity;
    let key = act
        .ui
        .disk
        .as_deref()
        .filter(|k| act.series.iter().any(|r| r.key == *k));
    let list = mounts(
        app,
        key.and_then(|k| act.series.iter().find(|r| r.key == k)),
    );
    if list.is_empty() {
        ui.label(
            RichText::new("SweepLoom has not read the size of a volume yet.")
                .color(theme::muted(ui)),
        );
        return;
    }
    let chosen = act
        .ui
        .volume
        .clone()
        .filter(|v| list.contains(v))
        .unwrap_or_else(|| list[0].clone());
    if list.len() > 1 {
        let mut pick = chosen.clone();
        let options: Vec<(String, String)> = list.iter().map(|m| (m.clone(), short(m))).collect();
        let refs: Vec<(&str, &str)> = options
            .iter()
            .map(|(m, s)| (m.as_str(), s.as_str()))
            .collect();
        if widgets_pick(ui, &mut pick, &refs) {
            app.disks.activity.ui.volume = Some(pick);
            return;
        }
    }
    chart(app, ui, f, &chosen);
}

fn widgets_pick(ui: &mut egui::Ui, value: &mut String, options: &[(&str, &str)]) -> bool {
    let mut index = options
        .iter()
        .position(|(m, _)| *m == value.as_str())
        .unwrap_or(0);
    let labelled: Vec<(usize, &str)> = options
        .iter()
        .enumerate()
        .map(|(i, (_, s))| (i, *s))
        .collect();
    let changed = crate::widgets::segmented(ui, &mut index, &labelled);
    if changed {
        *value = options[index].0.to_owned();
    }
    changed
}

fn chart(app: &SweepLoomApp, ui: &mut egui::Ui, f: &Frame, mount: &str) {
    let act = &app.disks.activity;
    let points = super::volumes::points(&act.volumes, std::path::Path::new(mount), DAYS, f.now);
    let used: Vec<(f64, Option<f32>)> = points
        .iter()
        .map(|(t, u, _)| (*t, Some(*u as f32)))
        .collect();
    let total: Vec<(f64, Option<f32>)> = points
        .iter()
        .map(|(t, _, n)| (*t, Some(*n as f32)))
        .collect();
    let now = f64::from(f.now);
    let forecast = forecast::forecast(&points, now);
    let ahead = forecast
        .zip(points.last())
        .map(|(fc, last)| extension((last.0, last.1), &fc, now))
        .unwrap_or_default();
    let marks = scan_marks(app, mount, now - f64::from(DAYS) * 86_400.0);
    let mark_refs: Vec<(f64, &str)> = marks.iter().map(|(t, s)| (*t, s.as_str())).collect();
    let mut lines = vec![
        Line {
            label: "used",
            color: theme::tone(ui, Tone::Info),
            style: Style::Area,
            points: &used,
        },
        Line {
            label: "size",
            color: theme::muted(ui),
            style: Style::MaxLine,
            points: &total,
        },
    ];
    if !ahead.is_empty() {
        lines.push(Line {
            label: "forecast",
            color: theme::tone(ui, Tone::Caution),
            style: Style::Dashed,
            points: &ahead,
        });
    }
    let t1 = ahead.last().map_or(now, |(t, _)| *t);
    let chart = TimeChart {
        lines: &lines,
        t0: now - f64::from(DAYS) * 86_400.0,
        t1,
        step_s: 3600.0 * 2.0,
        y_max: None,
        unit: Unit::Bytes,
        thresholds: &[],
        marks: &mark_refs,
        ribbon: None,
    };
    let size = vec2(
        ui.available_width(),
        (ui.available_height() - 20.0).max(40.0),
    );
    time_chart(ui, egui::Id::new("disks-activity-space"), &chart, size);
    let text = match forecast {
        Some(fc) => forecast::sentence(&short(mount), &fc, offset_now()),
        None => "No fill forecast yet: it needs 14 days of history and a steady trend.".to_owned(),
    };
    let label =
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::muted(ui))).truncate());
    label.on_hover_text(
        "A straight-line estimate from the last 30 days; cleanup or new installs change it.",
    );
}

#[cfg(test)]
#[path = "space_tests.rs"]
mod tests;
