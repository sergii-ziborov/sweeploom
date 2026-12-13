//! Idle sessions modal: what makes a session idle, the sessions with their evidence, and how much
//! memory stopping them would give back. Stopping lives in the Inspector a row opens.

use std::time::SystemTime;

use eframe::egui;
use sweeploom_core::{LiveSession, Recommendation, SessionActivity};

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
    summary(app).bytes
}

/// What the Overview tile and this modal both say about idle sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    /// Every session not marked Keep.
    pub count: usize,
    /// Those SweepLoom recommends stopping (Recommended or stronger).
    pub recommended: usize,
    /// Memory stopping all of them could give back.
    pub bytes: u64,
}

impl Summary {
    /// Caution once any is recommended; optional ones alone are only worth a look.
    pub(crate) const fn tone(self) -> Tone {
        if self.recommended > 0 {
            Tone::Caution
        } else if self.count > 0 {
            Tone::Neutral
        } else {
            Tone::Ok
        }
    }
}

/// The one definition of the idle count, shared by the tile and the modal.
pub(crate) fn summary(app: &SweepLoomApp) -> Summary {
    let list = idle(app);
    Summary {
        count: list.len(),
        recommended: (list.iter())
            .filter(|s| {
                matches!(
                    s.recommendation.recommendation,
                    Recommendation::Recommended | Recommendation::StronglyRecommended
                )
            })
            .count(),
        bytes: (list.iter())
            .map(|s| s.recommendation.estimated_reclaimable_rss)
            .sum(),
    }
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let sum = summary(app);
    Head {
        glyph: Glyph::Sessions,
        subtitle: format!(
            "{} idle of {} sessions · {} could be freed",
            sum.count,
            app.sessions.len(),
            format_bytes(sum.bytes)
        ),
        value: format_bytes(sum.bytes),
        tone: sum.tone(),
    }
}

/// What a session is doing, in plain words.
const fn activity_words(activity: SessionActivity) -> &'static str {
    match activity {
        SessionActivity::Active => "Doing visible work",
        SessionActivity::BackgroundActive => "Working in the background",
        SessionActivity::Idle => "Idle",
        SessionActivity::SleepingMemoryHeavy => "Idle and holding a lot of memory",
        SessionActivity::RunawayCpu => "Using the CPU without a break",
        SessionActivity::NetworkActive => "Busy on the network",
        SessionActivity::LikelyForgotten => "Probably forgotten",
        SessionActivity::OrphanCandidate => "Its parent app is gone",
        SessionActivity::Unknown => "Activity unknown",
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
                    "{}\nCPU {:.1} % · {} listening ports",
                    activity_words(s.activity),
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
