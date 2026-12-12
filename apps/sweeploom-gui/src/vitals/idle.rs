//! Idle sessions modal: what makes a session idle, the sessions with their evidence, and how much
//! memory stopping them would give back. Stopping lives in the Inspector a row opens.

use std::time::SystemTime;

use eframe::egui;
use sweeploom_core::{LiveSession, Recommendation};

use super::bodies::Head;
use super::kit::{self, GAP};
use super::names::Index;
use super::rows::{AppRow, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;
use crate::widgets;

/// Sessions SweepLoom would suggest stopping.
pub(crate) fn idle(app: &SweepLoomApp) -> Vec<&LiveSession> {
    let mut list: Vec<_> = app
        .sessions
        .iter()
        .filter(|s| s.recommendation.recommendation != Recommendation::Keep)
        .collect();
    list.sort_by_key(|s| std::cmp::Reverse(s.recommendation.estimated_reclaimable_rss));
    list
}

fn reclaim(app: &SweepLoomApp) -> u64 {
    idle(app)
        .iter()
        .map(|s| s.recommendation.estimated_reclaimable_rss)
        .sum()
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let list = idle(app);
    Head {
        glyph: Glyph::Sessions,
        subtitle: format!(
            "{} idle of {} sessions · {} could be freed",
            list.len(),
            app.sessions.len(),
            format_bytes(reclaim(app))
        ),
        value: format_bytes(reclaim(app)),
        tone: if list.is_empty() {
            Tone::Ok
        } else {
            Tone::Caution
        },
    }
}

/// Footer caption.
pub(super) fn caption(_app: &SweepLoomApp) -> &'static str {
    "Recommendations come from activity, CPU and child processes · nothing stops without your click"
}

/// When the session (or any of its processes) last did work.
fn idle_since(app: &SweepLoomApp, s: &LiveSession) -> Option<SystemTime> {
    let busy = s
        .processes
        .iter()
        .filter_map(|k| app.last_busy.get(k))
        .max()
        .copied();
    busy.max(s.observed_last_activity)
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::row(ui, 22.0, |ui| {
        widgets::caption(
            ui,
            format!(
                "{} idle · {} could be freed",
                idle(app).len(),
                format_bytes(reclaim(app))
            ),
        );
        widgets::info_mark(
            ui,
            "A session is idle when its processes used almost no CPU for a while, no terminal or editor is attached, and it has no open network work. Stronger recommendations need longer quiet and fewer blockers.",
        );
    });
    ui.add_space(GAP);
    let now = SystemTime::now();
    let index = Index::new(app);
    let rows: Vec<AppRow> = idle(app)
        .iter()
        .map(|s| {
            let since = idle_since(app, s).and_then(|t| now.duration_since(t).ok());
            let r = &s.recommendation;
            AppRow {
                subject: Some(Subject::Session(s.id)),
                title: index.title(s),
                cells: vec![
                    r.recommendation.label().into(),
                    since.map_or("—".into(), |d| format!("idle {}", kit::span(d.as_secs()))),
                    format_bytes(s.rss_bytes),
                    format_bytes(r.estimated_reclaimable_rss),
                    s.processes.len().to_string(),
                ],
                tone: match r.recommendation {
                    Recommendation::StronglyRecommended => Tone::Warn,
                    Recommendation::Recommended => Tone::Caution,
                    _ => Tone::Neutral,
                },
                spark: Vec::new(),
                hover: format!(
                    "{:?}\nCPU {:.1} % · {} listening ports",
                    s.activity,
                    s.cpu_percent,
                    s.network.listening_ports.len()
                ),
            }
        })
        .collect();
    if rows.is_empty() {
        kit::empty(
            ui,
            "No idle sessions right now. Long-quiet dev servers, agents and MCP servers show up here.",
        );
        return;
    }
    let cols = [
        ("Verdict", 140.0),
        ("Quiet for", 96.0),
        ("Resident", 80.0),
        ("Frees", 80.0),
        ("Processes", 72.0),
    ];
    app_table(app, ui, "vitals-idle", &cols, &rows, InspectTab::Overview);
}
