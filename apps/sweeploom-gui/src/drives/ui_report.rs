//! The run report and the small confirmations (B.7).

use std::path::Path;

use eframe::egui::{self, RichText, vec2};
use egui_extras::Column;

use super::DriveId;
use super::config_io::{LastRun, Status};
use super::ui_drive::{num, open_in_manager};
use super::ui_editor::{modal, sections};
use super::ui_tab::{Act, Flow};
use crate::format::format_bytes;
use crate::os_words;
use crate::theme::{self, Tone};
use crate::widgets;

/// A sentence for how a run ended.
pub(super) fn status_sentence(run: &LastRun) -> String {
    match run.status {
        Status::Done => "Done".to_owned(),
        Status::Errors => format!("Done with {} errors", run.errors.len()),
        Status::Cancelled => "Stopped".to_owned(),
        Status::Removed => "The drive was removed during the run".to_owned(),
        Status::NoSpace => format!("Not enough free space: {}", run.detail),
        Status::Review => run.detail.clone(),
        Status::Failed => format!("Failed: {}", run.detail.trim_end_matches('.')),
    }
}

/// The tone of a status.
pub(super) fn status_tone(status: Status) -> Tone {
    match status {
        Status::Done => Tone::Ok,
        Status::Cancelled => Tone::Muted,
        Status::Errors | Status::Review | Status::NoSpace => Tone::Caution,
        Status::Removed | Status::Failed => Tone::Warn,
    }
}

/// What a run did, one line per folder, and the errors.
pub(crate) struct Report {
    drive: String,
    runs: Vec<LastRun>,
}

impl Report {
    /// A report of `runs` on a drive.
    pub(super) fn new(drive: &str, runs: Vec<LastRun>) -> Self {
        Self {
            drive: drive.to_owned(),
            runs,
        }
    }

    pub(super) fn errors(&self) -> Vec<(&str, &str, &str)> {
        self.runs
            .iter()
            .flat_map(|run| {
                run.errors
                    .iter()
                    .map(move |(path, text)| (run.name.as_str(), path.as_str(), text.as_str()))
            })
            .collect()
    }
}

/// The report modal.
pub(super) fn report(ctx: &egui::Context, report: &mut Report) -> Flow {
    let title = format!("Report \u{b7} {}", report.drive);
    let mut flow = Flow::Open;
    let closed = modal(
        ctx,
        "drive-sync-report",
        &title,
        vec2(640.0, 440.0),
        |ui, size| {
            sections(
                ui,
                size,
                |ui| content(ui, report),
                |ui| {
                    if widgets::button(ui, "Close", true).clicked() {
                        flow = Flow::Close;
                    }
                },
            );
        },
    );
    if closed { Flow::Close } else { flow }
}

fn content(ui: &mut egui::Ui, report: &Report) {
    super::scroll::boxed(ui, "sync-report-runs", Some(110.0), [false, true], |ui| {
        for run in &report.runs {
            run_line(ui, run);
        }
    });
    let errors = report.errors();
    if errors.is_empty() {
        widgets::caption(ui, "No file failed.");
        return;
    }
    ui.label(
        RichText::new(format!("{} errors", num(errors.len())))
            .size(12.5)
            .color(theme::muted(ui)),
    );
    let height = ui.available_height().max(60.0);
    widgets::fit::mark_trailing(ui.ctx(), height);
    widgets::table(ui, "sync-report")
        .striped(true)
        .max_scroll_height(height - 32.0)
        .column(Column::exact(110.0).clip(true))
        .column(Column::exact(210.0).clip(true))
        .column(Column::remainder().clip(true))
        .header(24.0, |mut header| {
            for title in ["Folder", "Path", "What the system said"] {
                header.col(|ui| {
                    ui.label(RichText::new(title).size(12.0).color(theme::muted(ui)));
                });
            }
        })
        .body(|body| {
            body.rows(24.0, errors.len(), |mut row| {
                let (name, path, text) = errors[row.index()];
                for cell in [name, path, text] {
                    row.col(|ui| {
                        ui.add(egui::Label::new(cell).truncate());
                    });
                }
            });
        });
}

fn run_line(ui: &mut egui::Ui, run: &LastRun) {
    let tone = status_tone(run.status);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&run.name).strong());
        let color = theme::tone(ui, tone);
        ui.label(RichText::new(status_sentence(run)).color(color));
    });
    let mut parts = vec![format!("{} files", num(run.files)), format_bytes(run.bytes)];
    parts.extend((run.archived > 0).then(|| format!("{} archived", num(run.archived))));
    parts.extend((run.conflicts > 0).then(|| format!("{} conflicts", num(run.conflicts))));
    parts.extend((run.skipped > 0).then(|| format!("{} skipped", num(run.skipped))));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(parts.join(" \u{b7} "))
                .size(12.5)
                .color(theme::muted(ui)),
        );
        if let Some(dir) = &run.archive_dir
            && widgets::link_chip(ui, &format!("Open in {}", os_words::file_manager())).clicked()
        {
            open_in_manager(Path::new(dir));
        }
    });
}

/// A yes or no question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Confirm {
    /// Forget a drive.
    Forget { drive: DriveId, name: String },
    /// Prune a drive's archive.
    Clean { drive: DriveId, name: String },
    /// Remove a folder from a drive.
    RemoveJob {
        drive: DriveId,
        name: String,
        job: String,
    },
}

impl Confirm {
    /// Forget `name`.
    pub(super) fn forget(drive: DriveId, name: String, _job: String) -> Self {
        Self::Forget { drive, name }
    }

    /// Clean the archive of `name`.
    pub(super) fn clean(drive: DriveId, name: String, _job: String) -> Self {
        Self::Clean { drive, name }
    }

    /// Remove folder `name`.
    pub(super) fn remove_job(drive: DriveId, name: String, job: String) -> Self {
        Self::RemoveJob { drive, name, job }
    }

    pub(super) fn texts(&self) -> (String, &'static str, &'static str) {
        match self {
            Self::Forget { name, .. } => (
                format!("Forget {name}?"),
                "SweepLoom stops syncing and arming this drive and forgets its folders. The drive and the files on it are not touched.",
                "Forget drive",
            ),
            Self::Clean { name, .. } => (
                format!("Clean the archive of {name}?"),
                "Old copies of replaced and deleted files are removed from the drive's archive. The newest five runs always stay.",
                "Clean archive",
            ),
            Self::RemoveJob { name, .. } => (
                format!("Remove {name}?"),
                "SweepLoom stops syncing this folder. Files already on the drive stay there.",
                "Remove",
            ),
        }
    }

    pub(super) fn act(&self) -> Act {
        match self {
            Self::Forget { drive, .. } => Act::Forget(drive.clone()),
            Self::Clean { drive, .. } => Act::Clean(drive.clone()),
            Self::RemoveJob { drive, job, .. } => Act::RemoveJob(drive.clone(), job.clone()),
        }
    }
}

/// The confirmation modal.
pub(super) fn confirm(ctx: &egui::Context, confirm: &mut Confirm) -> Flow {
    let (title, text, button) = confirm.texts();
    let mut flow = Flow::Open;
    let closed = modal(
        ctx,
        "drive-sync-confirm",
        &title,
        vec2(440.0, 190.0),
        |ui, size| {
            sections(
                ui,
                size,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(13.5)).wrap());
                },
                |ui| {
                    if widgets::danger_button(ui, button, true).clicked() {
                        flow = Flow::Do(confirm.act());
                    }
                    if widgets::button(ui, "Cancel", true).clicked() {
                        flow = Flow::Close;
                    }
                },
            );
        },
    );
    if closed { Flow::Close } else { flow }
}
