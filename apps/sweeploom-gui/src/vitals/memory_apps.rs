//! Memory › Apps: processes (or sessions) by working set, private bytes, commit or growth, with the
//! peak, a resident-memory spark and a leak verdict. The Overview's "Leak suspects" block reuses the
//! rows. A row opens the Inspector over the modal.

use std::collections::HashMap;

use eframe::egui;
use sweeploom_history::peak_rss;
use sweeploom_hostperf::ProcMem;

use super::kit::{self, GAP};
use super::memory::parts;
use super::names::Index;
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;
use crate::widgets;

/// Growth above this many bytes per second marks a process as a leak suspect.
pub(super) const LEAK_BPS: f64 = 512.0 * 1024.0;

const PROCESS_COLS: &[Col] = &[
    ("Session", 84.0),
    ("Working set", 76.0),
    ("Private", 70.0),
    ("Commit", 70.0),
    ("Peak", 66.0),
    ("Growth", 80.0),
];

const SESSION_COLS: &[Col] = &[
    ("Kind", 120.0),
    ("Resident", 84.0),
    ("Of in use", 72.0),
    ("Processes", 72.0),
];

/// Ordering of the process table.
const SORTS: [(usize, &str); 4] = [
    (0, "Working set"),
    (1, "Private"),
    (2, "Commit"),
    (3, "Growth"),
];

/// Text and tone of a growth rate.
pub(super) fn growth(bps: Option<f64>) -> (String, Tone) {
    match bps {
        Some(b) if b >= LEAK_BPS => (format!("+{}/s", format_bytes(b as u64)), Tone::Warn),
        Some(b) if b > 1024.0 => (format!("+{}/s", format_bytes(b as u64)), Tone::Caution),
        Some(b) if b < -1024.0 => (format!("-{}/s", format_bytes((-b) as u64)), Tone::Ok),
        Some(_) => ("steady".into(), Tone::Neutral),
        None => ("—".into(), Tone::Neutral),
    }
}

/// Newest 60 resident-memory points of a process ring, oldest first.
fn rss_tail(ring: &sweeploom_history::Ring<sweeploom_history::Sample>) -> Vec<f32> {
    let take = ring.len().min(60);
    (0..take)
        .rev()
        .filter_map(|back| ring.recent(back).map(|s| s.rss_bytes as f32))
        .collect()
}

fn extra(app: &SweepLoomApp) -> HashMap<u32, ProcMem> {
    app.vitals
        .latest()
        .map(|n| n.proc_mem.iter().map(|p| (p.pid, p.clone())).collect())
        .unwrap_or_default()
}

/// Process rows in the order of `sort` (see `SORTS`), at most `limit`; with `growing`, only those
/// gaining more than 1 KiB/s.
fn process_rows(app: &SweepLoomApp, sort: usize, limit: usize, growing: bool) -> Vec<AppRow> {
    let index = Index::new(app);
    let extra = extra(app);
    let key = |p: &&sweeploom_core::ProcessSnapshot| -> f64 {
        let more = extra.get(&p.pid);
        match sort {
            1 => more.and_then(|m| m.private_bytes).unwrap_or(0) as f64,
            2 => more.and_then(|m| m.commit).unwrap_or(0) as f64,
            3 => more.and_then(|m| m.growth_bps).unwrap_or(f64::MIN),
            _ => p.rss_bytes as f64,
        }
    };
    let mut list: Vec<_> = (index.procs.iter())
        .filter(|p| {
            !growing
                || (extra.get(&p.pid))
                    .and_then(|m| m.growth_bps)
                    .is_some_and(|b| b > 1024.0)
        })
        .collect();
    list.sort_by(|a, b| key(b).total_cmp(&key(a)));
    list.iter()
        .take(limit)
        .map(|p| {
            let more = extra.get(&p.pid);
            let (grow, tone) = growth(more.and_then(|m| m.growth_bps));
            let history = app.history.get(p.key);
            AppRow {
                subject: Some(Subject::Process(p.key)),
                title: p.name.clone(),
                cells: vec![
                    index.session_label(p.key),
                    format_bytes(p.rss_bytes),
                    kit::bytes(more.and_then(|m| m.private_bytes)),
                    kit::bytes(more.and_then(|m| m.commit)),
                    history.map_or("—".into(), |h| format_bytes(peak_rss(&h.fast))),
                    grow,
                ],
                tone,
                spark: history.map(|h| rss_tail(&h.fast)).unwrap_or_default(),
                hover: if tone == Tone::Warn {
                    "Private memory keeps growing: a leak suspect. Watch it for a few minutes."
                        .into()
                } else {
                    format!(
                        "PID {} · {} page faults since start",
                        p.pid,
                        more.and_then(|m| m.page_faults)
                            .map_or("—".into(), kit::group_digits)
                    )
                },
            }
        })
        .collect()
}

fn session_rows(app: &SweepLoomApp) -> Vec<AppRow> {
    let index = Index::new(app);
    let in_use = parts(app).used().max(1);
    let mut list: Vec<_> = app.sessions.iter().collect();
    list.sort_by_key(|s| std::cmp::Reverse(s.rss_bytes));
    list.iter()
        .map(|s| AppRow {
            subject: Some(Subject::Session(s.id)),
            title: index.title(s),
            cells: vec![
                s.kind.label().into(),
                format_bytes(s.rss_bytes),
                format!("{:.1} %", s.rss_bytes as f64 * 100.0 / in_use as f64),
                s.processes.len().to_string(),
            ],
            tone: Tone::Neutral,
            spark: Vec::new(),
            hover: format!(
                "{} · could free about {}",
                s.recommendation.recommendation.label(),
                format_bytes(s.recommendation.estimated_reclaimable_rss)
            ),
        })
        .collect()
}

fn controls(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let (mut sessions, mut sort) = (app.vitals.view.sessions, app.vitals.view.sort);
    widgets::row(ui, 28.0, |ui| {
        if !crate::edition::STORE {
            widgets::segmented(
                ui,
                &mut sessions,
                &[(false, "Processes"), (true, "Sessions")],
            );
        }
        if !sessions {
            ui.add_space(GAP);
            widgets::segmented(ui, &mut sort, &SORTS);
        }
        widgets::info_mark(
            ui,
            "Working set: RAM the process touches now (shared pages count in every process that maps them). Private: memory only this process owns. Commit: what it reserved, in RAM or the page file. Growth: private bytes gained per second; steady growth is a leak suspect.",
        );
    });
    ui.add_space(GAP);
    let view = &mut app.vitals.view;
    if sessions != view.sessions || sort != view.sort {
        view.sessions = sessions;
        view.sort = sort;
        view.selected = None;
    }
    sessions && !crate::edition::STORE
}

pub(super) fn apps(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let sessions = controls(app, ui);
    let (rows, cols) = if sessions {
        (session_rows(app), SESSION_COLS)
    } else {
        (
            process_rows(app, app.vitals.view.sort, 200, false),
            PROCESS_COLS,
        )
    };
    app_table(
        app,
        ui,
        "vitals-memory-apps",
        cols,
        &rows,
        InspectTab::Overview,
    );
}

/// The Overview's trailing block: the fastest-growing processes, the leak suspects first.
pub(super) fn suspects(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::row(ui, 20.0, |ui| {
        ui.label(egui::RichText::new("Growing fastest").size(13.5).strong());
        widgets::info_mark(
            ui,
            "Processes whose private memory grew the most since the last reading. A process that keeps growing for minutes while idle is a leak suspect.",
        );
    });
    ui.add_space(4.0);
    let rows = process_rows(app, 3, 12, true);
    if rows.is_empty() {
        kit::empty(
            ui,
            "Nothing is growing right now. Processes whose private memory keeps rising show up here.",
        );
        return;
    }
    app_table(
        app,
        ui,
        "vitals-memory-suspects",
        PROCESS_COLS,
        &rows,
        InspectTab::Overview,
    );
}
