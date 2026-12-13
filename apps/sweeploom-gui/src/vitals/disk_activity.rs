//! Disk › Activity: read, write, busy and response now, the last minute as a chart, then either
//! every physical disk (throughput, busy, response, temperature) or the apps doing the most I/O.
//! While this tab is visible the modal asks the disk recorder for one-second samples.

use eframe::egui;

use super::kit::{self, GAP, kpi};
use super::names::Index;
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::disks::activity::{self, ActivityNow};
use crate::format::format_bytes;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Dest;
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::series::{Line, Style, TimeChart, Unit, time_chart};

/// Seconds of process I/O the apps list sums.
const APPS_S: u64 = 60;

const DISK_COLS: &[Col] = &[
    ("Read", 84.0),
    ("Write", 84.0),
    ("Busy", 60.0),
    ("Response", 74.0),
    ("Temp", 56.0),
];

const APP_COLS: &[Col] = &[
    ("Session", 96.0),
    ("Read", 84.0),
    ("Write", 84.0),
    ("Total 60 s", 84.0),
];

fn max_of(values: impl Iterator<Item = f32>) -> Option<f32> {
    values.fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))))
}

fn kpi_row(ui: &mut egui::Ui, now: &ActivityNow) {
    let busy = max_of(now.disks.iter().filter_map(|d| d.busy_pct));
    // The same All-disks number as Disks › Activity: weighted by requests, not the slowest.
    let resp = now.resp_ms;
    kit::kpis(
        ui,
        &[
            kpi(
                "Read",
                kit::rate(now.read_bps),
                "all disks".into(),
                "Bytes read from every physical disk per second.",
            ),
            kpi(
                "Write",
                kit::rate(now.write_bps),
                "all disks".into(),
                "Bytes written to every physical disk per second.",
            ),
            kpi(
                "Busy",
                kit::pct(busy),
                "busiest disk".into(),
                "Share of time the busiest disk had a request in flight. 100 % means always busy, not necessarily slow.",
            ),
            kpi(
                "Response",
                resp.map_or("—".into(), |r| format!("{r:.1} ms")),
                "all disks".into(),
                "Average time a request took. SSDs answer in well under a millisecond; tens of ms means waiting.",
            ),
        ],
    );
}

fn chart(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let series = activity::disk_series(app, None, 60);
    let read: Vec<(f64, Option<f32>)> = series.iter().map(|p| (p.0, p.1)).collect();
    let write: Vec<(f64, Option<f32>)> = series.iter().map(|p| (p.0, p.2)).collect();
    let lines = [
        Line {
            label: "Read",
            color: theme::tone(ui, Tone::Info),
            style: Style::Area,
            points: &read,
        },
        Line {
            label: "Write",
            color: theme::tone(ui, Tone::Caution),
            style: Style::Line,
            points: &write,
        },
    ];
    let t1 = series.last().map_or(0.0, |p| p.0);
    let chart = TimeChart {
        lines: &lines,
        t0: t1 - 60.0,
        t1,
        step_s: 5.0,
        y_max: None,
        unit: Unit::BytesPerSec,
        thresholds: &[],
        marks: &[],
        ribbon: None,
    };
    let size = egui::vec2(ui.available_width(), height);
    let _ = time_chart(ui, ui.id().with("disk-live"), &chart, size);
}

fn disk_rows(now: &ActivityNow) -> Vec<AppRow> {
    now.disks
        .iter()
        .map(|d| AppRow {
            subject: None,
            title: d.label.clone(),
            cells: vec![
                kit::rate(d.read_bps),
                kit::rate(d.write_bps),
                kit::pct(d.busy_pct),
                d.resp_ms.map_or("—".into(), |r| format!("{r:.2} ms")),
                d.temp_c.map_or("—".into(), |t| format!("{t} °C")),
            ],
            tone: if d.busy_pct.is_some_and(|b| b > 80.0) {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            spark: d.spark.clone(),
            hover: "Click to open this disk in Disks › Activity".into(),
        })
        .collect()
}

/// Processes by bytes read and written over the last minute, from the process I/O history.
pub(super) fn app_rows(app: &SweepLoomApp, now_ms: u64) -> Vec<AppRow> {
    let index = Index::new(app);
    let from = now_ms.saturating_sub(APPS_S * 1000);
    let mut list: Vec<(u64, u64, &sweeploom_core::ProcessSnapshot)> = index
        .procs
        .iter()
        .filter_map(|p| {
            let history = app.history.get(p.key)?;
            let (r, w) = history
                .io
                .iter()
                .filter(|s| s.at_unix_ms >= from)
                .fold((0, 0), |(r, w), s| (r + s.read, w + s.write));
            (r + w > 0).then_some((r, w, p))
        })
        .collect();
    list.sort_by_key(|(r, w, _)| std::cmp::Reverse(r + w));
    list.iter()
        .take(100)
        .map(|(r, w, p)| AppRow {
            subject: Some(Subject::Process(p.key)),
            title: p.name.clone(),
            cells: vec![
                index.session_label(p.key),
                kit::rate(*r as f64 / APPS_S as f64),
                kit::rate(*w as f64 / APPS_S as f64),
                format_bytes(r + w),
            ],
            tone: Tone::Neutral,
            spark: Vec::new(),
            hover: format!("PID {} · click for its open files and I/O", p.pid),
        })
        .collect()
}

fn apps_caption() -> &'static str {
    if cfg!(windows) {
        "All drives. Windows counts every read and write an app makes, including cached reads; it does not say which drive."
    } else if cfg!(target_os = "linux") {
        "All drives, storage-layer bytes."
    } else {
        "All drives."
    }
}

/// The [Per disk | Apps by I/O] switch; true for apps.
fn switch(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut apps = app.vitals.view.sessions;
    widgets::row(ui, 28.0, |ui| {
        widgets::segmented(ui, &mut apps, &[(false, "Per disk"), (true, "Apps by I/O")]);
        ui.add_space(GAP);
        let text = if apps {
            apps_caption()
        } else {
            "Each physical disk's own counters"
        };
        let label = egui::RichText::new(text).size(12.0).color(theme::muted(ui));
        ui.add(egui::Label::new(label).truncate())
            .on_hover_text(text);
    });
    if apps != app.vitals.view.sessions {
        app.vitals.view.sessions = apps;
        app.vitals.view.selected = None;
    }
    ui.add_space(4.0);
    apps
}

pub(super) fn activity(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let now = activity::now(app);
    if !activity::available(app) || now.disks.is_empty() {
        kit::empty(
            ui,
            "Disk counters are collecting… the first numbers appear within two seconds.",
        );
        return;
    }
    kpi_row(ui, &now);
    ui.add_space(GAP);
    let roomy = ui.available_height() > 420.0;
    chart(app, ui, if roomy { 160.0 } else { 104.0 });
    ui.add_space(GAP);
    if switch(app, ui) {
        let rows = app_rows(app, crate::scan_history::now_ms());
        if rows.is_empty() {
            kit::empty(ui, "No process read or wrote anything in the last minute.");
            return;
        }
        app_table(
            app,
            ui,
            "vitals-disk-apps",
            APP_COLS,
            &rows,
            InspectTab::Disk,
        );
        return;
    }
    let rows = disk_rows(&now);
    let picked = app_table(
        app,
        ui,
        "vitals-disk-activity",
        DISK_COLS,
        &rows,
        InspectTab::Disk,
    );
    if picked.is_some() {
        let view = crate::disks::DisksView::Activity;
        app.go(Dest::Tab(crate::top_tabs::TabKey::Disks(view)));
    }
}
