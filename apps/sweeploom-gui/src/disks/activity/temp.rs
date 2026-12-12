//! The Temperature pane: one line per disk, with the warning and critical thresholds dashed.
//!
//! Temperature is read every five minutes, so Live shows the last 24 hours; the other ranges follow
//! the toolbar. A disk that reports no sensor draws nothing and the pane says so.

use eframe::egui::{self, RichText, vec2};
use sweeploom_disks::activity::NO_TEMP;

use super::api::label_of;
use super::series::{Range, Rings};
use super::view::Frame;
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets::series::{Line, Style, Threshold, TimeChart, Unit, nice_max, time_chart};

/// `(unix seconds, degrees)` of every reading of `rings` in `t0..=t1`, oldest first.
pub(super) fn readings(rings: &Rings, range: Range, t0: u32, t1: u32) -> Vec<(f64, Option<f32>)> {
    rings
        .ring(if range == Range::Week {
            Range::Week
        } else {
            Range::Day
        })
        .since(t0)
        .filter(|p| p.at <= t1 && p.temp_c != NO_TEMP)
        .map(|p| (f64::from(p.at), Some(f32::from(p.temp_c))))
        .collect()
}

/// The lowest warning and critical threshold among `disks`.
pub(super) fn thresholds(disks: &[&Rings]) -> (Option<i16>, Option<i16>) {
    let lowest = |of: fn(&Rings) -> Option<i16>| disks.iter().filter_map(|r| of(r)).min();
    (lowest(|r| r.info.warn_c), lowest(|r| r.info.crit_c))
}

/// Draw the pane in the rest of the card.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, f: &Frame) {
    let act = &app.disks.activity;
    let key = act
        .ui
        .disk
        .as_deref()
        .filter(|k| act.series.iter().any(|r| r.key == *k));
    let disks: Vec<&Rings> = act
        .series
        .iter()
        .filter(|r| key.is_none_or(|k| r.key == k))
        .collect();
    let (range, t1) = if f.range == Range::Live {
        (Range::Day, f.now)
    } else {
        (f.range, f.t1)
    };
    let t0 = t1.saturating_sub(range.span_s());
    let labels: Vec<String> = disks.iter().map(|r| label_of(app, r)).collect();
    let points: Vec<Vec<(f64, Option<f32>)>> =
        disks.iter().map(|r| readings(r, range, t0, t1)).collect();
    if points.iter().all(Vec::is_empty) {
        ui.label(
            RichText::new("No temperature sensor reported for this disk.").color(theme::muted(ui)),
        );
        return;
    }
    if disks.len() > 1 {
        legend(ui, &labels);
    }
    let lines: Vec<Line<'_>> = points
        .iter()
        .zip(&labels)
        .enumerate()
        .map(|(i, (p, label))| Line {
            label,
            color: theme::series(ui, i),
            style: Style::Line,
            points: p,
        })
        .collect();
    let (warn, crit) = thresholds(&disks);
    let (warn_label, crit_label) = (
        warn.map(|w| format!("warning {w} \u{b0}C")),
        crit.map(|c| format!("critical {c} \u{b0}C")),
    );
    let mut marks = Vec::new();
    if let (Some(v), Some(l)) = (warn, &warn_label) {
        marks.push(Threshold {
            value: f32::from(v),
            color: theme::tone(ui, Tone::Caution),
            label: l,
        });
    }
    if let (Some(v), Some(l)) = (crit, &crit_label) {
        marks.push(Threshold {
            value: f32::from(v),
            color: theme::tone(ui, Tone::Warn),
            label: l,
        });
    }
    let data_max = points
        .iter()
        .flatten()
        .filter_map(|(_, v)| *v)
        .fold(0.0_f32, f32::max);
    let top = marks.iter().map(|t| t.value).fold(data_max, f32::max);
    let chart = TimeChart {
        lines: &lines,
        t0: f64::from(t0),
        t1: f64::from(t1),
        step_s: if range == Range::Week { 3600.0 } else { 300.0 },
        y_max: Some(nice_max(top * 1.05)),
        unit: Unit::Celsius,
        thresholds: &marks,
        marks: &[],
        ribbon: None,
    };
    let size = vec2(ui.available_width(), ui.available_height());
    time_chart(ui, egui::Id::new("disks-activity-temp"), &chart, size);
}

fn legend(ui: &mut egui::Ui, labels: &[String]) {
    ui.horizontal(|ui| {
        for (i, label) in labels.iter().enumerate() {
            ui.label(
                RichText::new(format!("\u{25a0} {label}"))
                    .size(11.5)
                    .color(theme::series(ui, i)),
            );
        }
    });
}

#[cfg(test)]
#[path = "temp_tests.rs"]
mod tests;
