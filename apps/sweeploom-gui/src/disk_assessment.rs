//! Independent Clean, Trash and permanent-deletion decisions for Cleanup rows.
use std::path::{Path, PathBuf};

use eframe::egui;
use sweeploom_core::{Candidate, DeletionStrategy, UserPolicy};
use sweeploom_exec::{prepare_delete, prepare_trash};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets;

/// Whether one action is available, with a concrete explanation either way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActionAvailability {
    pub available: bool,
    pub reason: String,
}

/// The three filesystem actions; a Clean blocker is not a manual-delete blocker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Assessment {
    pub clean: ActionAvailability,
    pub trash: ActionAvailability,
    pub delete: ActionAvailability,
}

pub(crate) fn assess(candidate: &Candidate, home: &Path) -> Assessment {
    Assessment {
        clean: clean(candidate),
        trash: manual(
            prepare_trash(&candidate.path, home),
            "Can be moved to the Recycle Bin and restored later.",
        ),
        delete: manual(
            prepare_delete(&candidate.path, home),
            "Can be permanently deleted after explicit confirmation.",
        ),
    }
}

fn clean(candidate: &Candidate) -> ActionAvailability {
    if super::can_clean(candidate) {
        return available("Regenerable output; safety checks run again before deletion.");
    }
    if candidate.deletion != DeletionStrategy::PermanentGenerated {
        return blocked("This is not generated or regenerable content.");
    }
    if let Some(reason) = candidate.block_reason() {
        return blocked(reason);
    }
    let reason = match candidate.user_policy {
        UserPolicy::Keep => "You chose to keep it.",
        UserPolicy::NeverClean => "It is marked never clean.",
        UserPolicy::PinProject => "Its project is pinned.",
        _ => "Safety policy blocks generated cleanup.",
    };
    blocked(reason)
}

fn manual<T>(result: Result<T, String>, reason: &str) -> ActionAvailability {
    match result {
        Ok(_) => available(reason),
        Err(reason) => blocked(reason),
    }
}

fn available(reason: impl Into<String>) -> ActionAvailability {
    ActionAvailability {
        available: true,
        reason: reason.into(),
    }
}

fn blocked(reason: impl Into<String>) -> ActionAvailability {
    ActionAvailability {
        available: false,
        reason: reason.into(),
    }
}

/// A lazy selection and per-row explanation panel for Project output.
pub(crate) fn assessment_panel(app: &SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    egui::CollapsingHeader::new("What can I do?")
        .id_salt("cleanup-action-assessment")
        .default_open(false)
        .show(ui, |ui| {
            let candidates = super::selection::top_level(
                app.review
                    .iter()
                    .filter(|row| paths.contains(&row.candidate.path))
                    .map(|row| row.candidate.clone())
                    .collect(),
            );
            let rows: Vec<_> = candidates
                .into_iter()
                .map(|candidate| {
                    let assessment = assess(&candidate, &app.locations.home);
                    (candidate, assessment)
                })
                .collect();
            summary_line(ui, &rows, "Clean generated", |item| &item.clean);
            summary_line(ui, &rows, "Recycle Bin", |item| &item.trash);
            summary_line(ui, &rows, "Permanently delete", |item| &item.delete);
            ui.add_space(theme::XS);
            for (candidate, assessment) in &rows {
                row_panel(ui, candidate, assessment);
            }
        });
    ui.add_space(theme::XS);
}

fn summary_line(
    ui: &mut egui::Ui,
    rows: &[(Candidate, Assessment)],
    label: &str,
    pick: fn(&Assessment) -> &ActionAvailability,
) {
    let mut count = 0;
    let mut bytes = 0;
    for (candidate, assessment) in rows {
        if pick(assessment).available {
            count += 1;
            bytes += candidate.allocated_bytes.unwrap_or(candidate.logical_bytes);
        }
    }
    widgets::caption(
        ui,
        format!("{label}: {count} item(s), {}", format_bytes(bytes)),
    );
}

fn row_panel(ui: &mut egui::Ui, candidate: &Candidate, assessment: &Assessment) {
    let name = candidate.path.file_name().map_or_else(
        || candidate.path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    egui::CollapsingHeader::new(name)
        .id_salt(("cleanup-assessment-row", &candidate.path))
        .default_open(false)
        .show(ui, |ui| {
            action_line(ui, "Clean generated", &assessment.clean);
            action_line(ui, "Recycle Bin", &assessment.trash);
            action_line(ui, "Permanently delete", &assessment.delete);
        });
}

fn action_line(ui: &mut egui::Ui, label: &str, action: &ActionAvailability) {
    let tone = if action.available {
        Tone::Ok
    } else {
        Tone::Muted
    };
    let text = format!("{label}: {}", action.reason);
    ui.add(egui::Label::new(egui::RichText::new(text).color(theme::tone(ui, tone))).wrap());
}
