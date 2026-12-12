//! Disk › Reclaim: Cleanup's candidates with kind, size, file count and safety. The row Worth a look
//! was opened on is selected; a click opens Cleanup.

use eframe::egui;
use sweeploom_core::SafetyLevel;

use super::Focus;
use super::kit::{self, GAP};
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::inspect::InspectTab;
use crate::nav::Dest;
use crate::theme::Tone;
use crate::widgets;

const COLS: &[Col] = &[
    ("Kind", 120.0),
    ("Size", 80.0),
    ("Files", 80.0),
    ("Safety", 84.0),
];

fn rows(app: &SweepLoomApp) -> Vec<AppRow> {
    app.review
        .iter()
        .map(|r| {
            let level = r.candidate.safety.level;
            AppRow {
                subject: None,
                title: crate::format::row_caption(&r.title),
                cells: vec![
                    format!("{:?}", r.candidate.kind),
                    format_bytes(r.candidate.logical_bytes),
                    kit::group_digits(r.candidate.file_count),
                    level.label().into(),
                ],
                tone: match level {
                    SafetyLevel::Safe => Tone::Ok,
                    SafetyLevel::LowRisk => Tone::Info,
                    _ => Tone::Caution,
                },
                spark: Vec::new(),
                hover: format!(
                    "{}\nClick to review it in Cleanup",
                    r.candidate.path.display()
                ),
            }
        })
        .collect()
}

pub(super) fn reclaim(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let total: u64 = app.review.iter().map(|r| r.candidate.logical_bytes).sum();
    widgets::row(ui, 24.0, |ui| {
        widgets::caption(
            ui,
            format!(
                "{} Cleanup candidates · {} could be freed · click a row to open it in Cleanup",
                app.review.len(),
                format_bytes(total)
            ),
        );
    });
    ui.add_space(GAP);
    if app.review.is_empty() {
        kit::empty(
            ui,
            "Nothing to reclaim yet. Cleanup measures build output, dependencies and caches.",
        );
        return;
    }
    if app.vitals.view.selected.is_none()
        && let Some(Focus::Path(path)) = app.vitals.focus()
    {
        let path = path.clone();
        app.vitals.view.selected = app.review.iter().position(|r| r.candidate.path == path);
        app.vitals.view.scroll = app.vitals.view.selected;
    }
    let rows = rows(app);
    if app_table(
        app,
        ui,
        "vitals-disk-reclaim",
        COLS,
        &rows,
        InspectTab::Overview,
    )
    .is_some()
    {
        app.go(Dest::ProjectOutput);
    }
}
