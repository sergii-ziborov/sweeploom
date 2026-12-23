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
        ..assess_path(&candidate.path, home)
    }
}

/// Filesystem actions for any Explorer selection, even without a cleanup candidate.
pub(crate) fn assess_path(path: &Path, home: &Path) -> Assessment {
    Assessment {
        clean: blocked("No generated-output evidence; use a manual action if intended."),
        trash: manual(
            prepare_trash(path, home),
            &format!(
                "Can be moved to the {} and restored later.",
                crate::platform::trash_name()
            ),
        ),
        delete: manual(
            prepare_delete(path, home),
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

/// The three answers for a selected path. A path the review has a verdict for gets its own
/// Clean answer; any other path is answered from what a Clean click would do with it.
fn assess_selected_path(app: &SweepLoomApp, path: &Path) -> Assessment {
    if let Some(row) = app.review.iter().find(|row| row.candidate.path == path) {
        return assess(&row.candidate, &app.locations.home);
    }
    let paths = [path.to_path_buf()];
    let clean = if app.clean_possible(&paths) {
        available("Not checked yet: Clean generated checks what is inside, then asks to confirm.")
    } else {
        blocked("Nothing regenerable inside: not build output, a project or a known cache.")
    };
    Assessment {
        clean,
        ..assess_path(path, &app.locations.home)
    }
}

/// A lazy selection and per-row explanation panel for the Explorer selection.
pub(crate) fn assessment_panel(app: &SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    egui::CollapsingHeader::new("What can I do?")
        .id_salt("cleanup-action-assessment")
        .default_open(false)
        .show(ui, |ui| {
            let rows: Vec<_> = paths
                .iter()
                .map(|path| {
                    let bytes = app
                        .inventory
                        .as_ref()
                        .and_then(|report| report.node(path))
                        .map_or(0, |node| node.disk_bytes());
                    (path.as_path(), bytes, assess_selected_path(app, path))
                })
                .collect();
            summary_line(ui, &rows, "Clean generated", |item| &item.clean);
            summary_line(ui, &rows, crate::platform::trash_name(), |item| &item.trash);
            summary_line(ui, &rows, "Permanently delete", |item| &item.delete);
            ui.add_space(theme::XS);
            for (path, _, assessment) in &rows {
                row_panel(ui, path, assessment);
            }
        });
    ui.add_space(theme::XS);
}

fn summary_line(
    ui: &mut egui::Ui,
    rows: &[(&Path, u64, Assessment)],
    label: &str,
    pick: fn(&Assessment) -> &ActionAvailability,
) {
    let mut count = 0;
    let mut bytes = 0;
    for (_, size, assessment) in rows {
        if pick(assessment).available {
            count += 1;
            bytes += size;
        }
    }
    let detail = if bytes > 0 {
        format!(", {}", format_bytes(bytes))
    } else {
        String::new()
    };
    widgets::caption(ui, format!("{label}: {count} item(s){detail}"));
}

fn row_panel(ui: &mut egui::Ui, path: &Path, assessment: &Assessment) {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    egui::CollapsingHeader::new(name)
        .id_salt(("cleanup-assessment-row", path))
        .default_open(false)
        .show(ui, |ui| {
            action_line(ui, "Clean generated", &assessment.clean);
            action_line(ui, crate::platform::trash_name(), &assessment.trash);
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
