//! The activity card of an `app.spike` or `app.trend` alert: the last 30 minutes of the metric,
//! the usual band and the spike line, drawn with M0's `time_chart`; plus Snooze and Relearn.

use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::theme::{self, Tone};
use crate::watch::activity::{Cmd, Metric, Series, shown, value};
use crate::watch::types::Alert;
use crate::widgets::series::{Line, Style, Threshold, TimeChart, Unit, time_chart};

const HEIGHT: f32 = 120.0;

const fn unit(metric: Metric) -> Unit {
    match metric {
        Metric::Cpu => Unit::Percent,
        Metric::Read | Metric::Write | Metric::Up | Metric::Down => Unit::BytesPerSec,
        Metric::Conns | Metric::Kids => Unit::Count,
    }
}

/// Chart values: rates are MB/s in the engine, bytes per second on the axis.
fn scaled(metric: Metric, x: f32) -> f32 {
    match unit(metric) {
        Unit::BytesPerSec => x * 1_000_000.0,
        _ => x,
    }
}

/// The card, when the alert has a chart.
pub(super) fn card(ui: &mut egui::Ui, alert: &Alert) {
    let Some((actor, metric, series)) = shown(|s| s.series.get(&alert.id).cloned()) else {
        return;
    };
    ui.add_space(theme::SM);
    ui.label(
        RichText::new("Activity, last 30 minutes")
            .size(13.5)
            .strong(),
    );
    chart(ui, alert, metric, &series);
    let usual = format!(
        "Usual at this time of day: {} (band {} to {}); a spike would be {}",
        value(metric, series.typical),
        value(metric, series.band.0),
        value(metric, series.band.1),
        value(metric, series.line)
    );
    ui.add(egui::Label::new(RichText::new(usual).size(12.0).color(theme::muted(ui))).wrap());
    ui.horizontal_wrapped(|ui| {
        if ui.button("Snooze this app for 1 hour").clicked() {
            let cmd = Cmd::Snooze(actor.clone(), metric, Duration::from_secs(3_600));
            shown(|s| s.cmds.push(cmd));
        }
        let relearn = RichText::new("Relearn this app's normal").color(theme::tone(ui, Tone::Warn));
        if ui.button(relearn).clicked() {
            shown(|s| s.cmds.push(Cmd::Relearn(Some(actor.clone()))));
        }
    });
}

fn chart(ui: &mut egui::Ui, alert: &Alert, metric: Metric, series: &Series) {
    let points: Vec<(f64, Option<f32>)> = (series.points.iter())
        .map(|(t, x)| (*t, Some(scaled(metric, *x))))
        .collect();
    let band: Vec<(f64, Option<f32>)> = (series.points.iter())
        .map(|(t, _)| (*t, Some(scaled(metric, series.band.1))))
        .collect();
    let (t0, t1) = match (points.first(), points.last()) {
        (Some(a), Some(b)) if b.0 > a.0 => (a.0, b.0),
        (Some(a), _) => (a.0 - 1_800.0, a.0),
        _ => return,
    };
    let lines = [
        Line {
            label: "usual band",
            color: theme::tone_bg(ui, Tone::Ok),
            style: Style::Area,
            points: &band,
        },
        Line {
            label: metric.word(),
            color: theme::series(ui, 0),
            style: Style::Line,
            points: &points,
        },
    ];
    let thresholds = [
        Threshold {
            value: scaled(metric, series.typical),
            color: theme::tone(ui, Tone::Ok),
            label: "usual",
        },
        Threshold {
            value: scaled(metric, series.line),
            color: theme::tone(ui, Tone::Warn),
            label: "spike",
        },
    ];
    let chart = TimeChart {
        lines: &lines,
        t0,
        t1,
        step_s: 30.0,
        y_max: None,
        unit: unit(metric),
        thresholds: &thresholds,
        marks: &[],
        ribbon: None,
    };
    let size = egui::vec2(ui.available_width().min(560.0), HEIGHT);
    let _ = time_chart(ui, egui::Id::new(("w2-chart", alert.id)), &chart, size);
}
