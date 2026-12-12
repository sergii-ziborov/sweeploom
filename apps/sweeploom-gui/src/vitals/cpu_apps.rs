//! CPU › Apps: every process (or session) by CPU now, with the 5-minute average, a 60-sample
//! spark and memory. A row opens the Inspector over the modal. The Overview's "Busiest processes"
//! block reuses the same rows.

use eframe::egui;
use sweeploom_history::{peak_rss, spark_tail, summarize_rings};

use super::kit::GAP;
use super::names::Index;
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;
use crate::widgets::{self, cpu_cores};

const PROCESS_COLS: &[Col] = &[
    ("Session", 96.0),
    ("CPU", 62.0),
    ("Avg 5 min", 72.0),
    ("Memory", 72.0),
    ("Peak", 72.0),
];

const SESSION_COLS: &[Col] = &[
    ("Kind", 120.0),
    ("CPU", 70.0),
    ("Processes", 76.0),
    ("Memory", 80.0),
];

/// Processes by CPU now, at most `limit`.
fn process_rows(app: &SweepLoomApp, cores: usize, limit: usize) -> Vec<AppRow> {
    let label = |v: f32| crate::format::cpu_percent_label(v, cores);
    let index = Index::new(app);
    let mut list: Vec<_> = index.procs.iter().collect();
    list.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
    list.iter()
        .take(limit)
        .map(|p| {
            let history = app.history.get(p.key);
            let summary = history.map(|h| summarize_rings(&h.fast, &h.slow));
            let exe = p
                .exe
                .as_ref()
                .map_or_else(String::new, |e| e.display().to_string());
            AppRow {
                subject: Some(Subject::Process(p.key)),
                title: p.name.clone(),
                cells: vec![
                    index.session_label(p.key),
                    label(p.cpu_percent),
                    summary.and_then(|s| s.avg_5m).map_or("—".into(), label),
                    format_bytes(p.rss_bytes),
                    history.map_or("—".into(), |h| format_bytes(peak_rss(&h.fast))),
                ],
                tone: Tone::Neutral,
                spark: history.map(|h| spark_tail(&h.fast, 60)).unwrap_or_default(),
                hover: format!("PID {} · {exe}", p.pid),
            }
        })
        .collect()
}

fn session_rows(app: &SweepLoomApp, cores: usize) -> Vec<AppRow> {
    let label = |v: f32| crate::format::cpu_percent_label(v, cores);
    let index = Index::new(app);
    let mut list: Vec<_> = app.sessions.iter().collect();
    list.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
    list.iter()
        .map(|s| AppRow {
            subject: Some(Subject::Session(s.id)),
            title: index.title(s),
            cells: vec![
                s.kind.label().into(),
                label(s.cpu_percent),
                s.processes.len().to_string(),
                format_bytes(s.rss_bytes),
            ],
            tone: Tone::Neutral,
            spark: Vec::new(),
            hover: s.recommendation.recommendation.label().to_owned(),
        })
        .collect()
}

pub(super) fn apps(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let sessions = mode(app, ui, "Sorted by CPU now · click a row for the Inspector");
    let cores = cpu_cores::history(ui.ctx()).cores.len().max(1);
    let (rows, cols) = if sessions {
        (session_rows(app, cores), SESSION_COLS)
    } else {
        (process_rows(app, cores, 200), PROCESS_COLS)
    };
    app_table(
        app,
        ui,
        "vitals-cpu-apps",
        cols,
        &rows,
        InspectTab::Overview,
    );
}

/// The Overview's trailing block: the busiest processes now.
pub(super) fn busiest(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::row(ui, 20.0, |ui| {
        ui.label(egui::RichText::new("Busiest processes").size(13.5).strong());
        widgets::info_mark(
            ui,
            "The processes using the most CPU right now. Click one to inspect it; the Apps tab lists all of them.",
        );
    });
    ui.add_space(4.0);
    let cores = cpu_cores::history(ui.ctx()).cores.len().max(1);
    let rows = process_rows(app, cores, 12);
    app_table(
        app,
        ui,
        "vitals-cpu-busiest",
        PROCESS_COLS,
        &rows,
        InspectTab::Overview,
    );
}

/// The [Processes | Sessions] switch with a caption; true for sessions.
pub(super) fn mode(app: &mut SweepLoomApp, ui: &mut egui::Ui, caption: &str) -> bool {
    let mut sessions = app.vitals.view.sessions;
    widgets::row(ui, 28.0, |ui| {
        if !crate::edition::STORE {
            widgets::segmented(
                ui,
                &mut sessions,
                &[(false, "Processes"), (true, "Sessions")],
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, caption)
        });
    });
    ui.add_space(GAP);
    if sessions != app.vitals.view.sessions {
        app.vitals.view.sessions = sessions;
        app.vitals.view.selected = None;
    }
    sessions && !crate::edition::STORE
}
