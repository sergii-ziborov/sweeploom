//! Preview (dry run): what a run would do, before it does anything (B.7).

use eframe::egui::{self, Align, Layout, RichText, vec2};
use egui_extras::Column;
use sweeploom_drivesync::{Action, ConflictRule, Job, Plan, SkipReason};

use super::DriveId;
use super::ui_drive::{num, review_text};
use super::ui_editor::{modal, sections};
use super::ui_tab::{Act, Flow};
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets;

/// Row height of the table.
const ROW: f32 = 24.0;

/// The filter chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Chip {
    All,
    Copy,
    Update,
    Delete,
    Conflict,
    Skipped,
}

/// A dry run, loading or ready.
pub(crate) struct Preview {
    drive_name: String,
    drive: String,
    job: Job,
    plan: Option<Result<Plan, String>>,
    chip: Chip,
}

impl Preview {
    /// A preview that waits for the worker's plan.
    pub(super) fn new(drive_name: &str, drive: &str, job: &Job) -> Self {
        Self {
            drive_name: drive_name.to_owned(),
            drive: drive.to_owned(),
            job: job.clone(),
            plan: None,
            chip: Chip::All,
        }
    }

    /// This preview is for that drive and job.
    pub(super) fn is(&self, drive: &str, job: &str) -> bool {
        self.drive == drive && self.job.id == job
    }

    /// The plan (or why there is none) arrived.
    pub(super) fn set(&mut self, plan: Result<Plan, String>) {
        self.plan = Some(plan);
    }

    /// The plan, when there is one.
    pub(super) fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref().and_then(|plan| plan.as_ref().ok())
    }
}

/// Which chip an action belongs to, and its label.
pub(super) fn kind_of(action: &Action) -> (Chip, &'static str) {
    match action {
        Action::MkDir { .. } => (Chip::All, "Folder"),
        Action::Copy { .. } => (Chip::Copy, "Copy"),
        Action::Update { .. } => (Chip::Update, "Update"),
        Action::CaseRename { .. } => (Chip::Update, "Rename"),
        Action::Conflict { .. } => (Chip::Conflict, "Conflict"),
        Action::Delete { .. } => (Chip::Delete, "Delete"),
        Action::Skip { .. } => (Chip::Skipped, "Skipped"),
    }
}

fn skip_text(reason: &SkipReason) -> &'static str {
    match reason {
        SkipReason::Excluded => "Excluded by a pattern",
        SkipReason::Symlink => "A link; links are not followed",
        SkipReason::Unreadable(_) => "Could not be read",
        SkipReason::TooLargeForFs => "Too large for this drive's file system",
        SkipReason::NameInvalidOnTarget => "The name is not valid on the drive",
        SkipReason::CaseCollision => "Two names differ only in letter case",
        SkipReason::SourceChanging => "Changed while it was being copied",
        SkipReason::CloudOnly => "Online-only cloud file",
    }
}

/// The path, the size and the reason shown for an action.
pub(super) fn describe(action: &Action) -> (String, Option<u64>, String) {
    let path = |rel: &sweeploom_drivesync::RelPath| rel.0.replace('/', "\\");
    match action {
        Action::MkDir { rel } => (path(rel), None, "New folder".to_owned()),
        Action::Copy { rel, size, .. } => (path(rel), Some(*size), "New on the drive".to_owned()),
        Action::Update {
            rel, size, archive, ..
        } => {
            let why = if *archive {
                "Replaces an older copy; the old one is archived"
            } else {
                "Replaces an older copy"
            };
            (path(rel), Some(*size), why.to_owned())
        }
        Action::CaseRename { from, to } => (
            format!("{} \u{203a} {}", path(from), path(to)),
            None,
            "Letter case changed".to_owned(),
        ),
        Action::Conflict { rel, resolution } => {
            let why = match resolution {
                ConflictRule::KeepBoth => "Both kept; the drive copy is renamed",
                ConflictRule::SourceWins => "Source wins; the old copy is archived",
                ConflictRule::Skip => "Left as it is",
            };
            (path(rel), None, why.to_owned())
        }
        Action::Delete { rel } => (path(rel), None, "Moved to the archive".to_owned()),
        Action::Skip { rel, reason } => (path(rel), None, skip_text(reason).to_owned()),
    }
}

/// "Copy 1,204 (2.3 GB) \u{b7} Update 31 \u{b7} Delete \u{203a} archive 12 \u{b7} Conflicts 2 \u{b7} Skipped 5".
pub(super) fn summary(plan: &Plan) -> String {
    let t = &plan.totals;
    format!(
        "Copy {} ({}) \u{b7} Update {} \u{b7} Delete \u{203a} archive {} \u{b7} Conflicts {} \u{b7} Skipped {}",
        num(t.copy_files),
        format_bytes(t.copy_bytes),
        num(t.update_files),
        num(t.delete_files),
        num(t.conflicts),
        num(t.skipped)
    )
}

/// Indexes of the actions a chip shows.
pub(super) fn shown(plan: &Plan, chip: Chip) -> Vec<usize> {
    let wanted = |action: &Action| chip == Chip::All || kind_of(action).0 == chip;
    plan.actions
        .iter()
        .enumerate()
        .filter(|(_, a)| wanted(a))
        .map(|(at, _)| at)
        .collect()
}

/// The modal.
pub(super) fn show(ctx: &egui::Context, preview: &mut Preview) -> Flow {
    let title = format!(
        "Preview \u{b7} {} \u{b7} {}",
        preview.drive_name, preview.job.name
    );
    let review = preview.plan().is_some_and(|plan| plan.review.is_some());
    let ready = preview.plan().is_some();
    let (mut run, mut close) = (false, false);
    let closed = modal(
        ctx,
        "drive-sync-preview",
        &title,
        vec2(760.0, 520.0),
        |ui, size| {
            sections(
                ui,
                size,
                |ui| content(ui, preview),
                |ui| {
                    let label = if review { "Run anyway" } else { "Run now" };
                    let primary =
                        ui.add_enabled(ready, egui::Button::new(RichText::new(label).strong()));
                    run = widgets::pointer(primary).clicked();
                    close = widgets::button(ui, "Close", true).clicked();
                },
            );
        },
    );
    match preview.plan().cloned() {
        Some(plan) if run => Flow::Do(Act::RunPlan(
            DriveId(preview.drive.clone()),
            preview.job.clone(),
            Box::new(plan),
        )),
        _ if closed || close => Flow::Close,
        _ => Flow::Open,
    }
}

fn content(ui: &mut egui::Ui, preview: &mut Preview) {
    let plan = match &preview.plan {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label("Planning\u{2026}");
            });
            return;
        }
        Some(Err(text)) => {
            let color = theme::tone(ui, Tone::Warn);
            ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
            return;
        }
        Some(Ok(plan)) => plan,
    };
    if let Some(reason) = &plan.review {
        let color = theme::tone(ui, Tone::Caution);
        ui.add(
            egui::Label::new(RichText::new(review_text(reason)).size(13.0).color(color)).truncate(),
        );
    }
    ui.add(
        egui::Label::new(
            RichText::new(summary(plan))
                .size(12.5)
                .color(theme::muted(ui)),
        )
        .truncate(),
    );
    chips(ui, plan, &mut preview.chip);
    let rows = shown(plan, preview.chip);
    table(ui, plan, &rows);
}

fn chips(ui: &mut egui::Ui, plan: &Plan, chip: &mut Chip) {
    let count = |c| shown(plan, c).len();
    let labels: Vec<(Chip, String)> = [
        (Chip::All, "All"),
        (Chip::Copy, "Copy"),
        (Chip::Update, "Update"),
        (Chip::Delete, "Delete"),
        (Chip::Conflict, "Conflict"),
        (Chip::Skipped, "Skipped"),
    ]
    .into_iter()
    .map(|(c, text)| (c, format!("{text} {}", num(count(c)))))
    .collect();
    let options: Vec<(Chip, &str)> = labels.iter().map(|(c, text)| (*c, text.as_str())).collect();
    widgets::segmented_wrap(ui, chip, &options);
}

fn table(ui: &mut egui::Ui, plan: &Plan, rows: &[usize]) {
    let height = ui.available_height().max(60.0);
    widgets::fit::mark_trailing(ui.ctx(), height);
    widgets::table(ui, "sync-preview")
        .striped(true)
        .max_scroll_height(height - ROW - 8.0)
        .column(Column::exact(70.0))
        .column(Column::remainder().clip(true))
        .column(Column::exact(72.0))
        .column(Column::exact(210.0).clip(true))
        .header(ROW, |mut header| {
            for title in ["Action", "Path", "Size", "Reason"] {
                header.col(|ui| {
                    ui.label(RichText::new(title).size(12.0).color(theme::muted(ui)));
                });
            }
        })
        .body(|body| {
            body.rows(ROW, rows.len(), |mut row| {
                let action = &plan.actions[rows[row.index()]];
                let (_, kind) = kind_of(action);
                let (path, size, why) = describe(action);
                row.col(|ui| {
                    ui.label(kind);
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(path).truncate());
                });
                row.col(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(size.map(format_bytes).unwrap_or_default());
                    });
                });
                row.col(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(why).size(12.0).color(theme::muted(ui)))
                            .truncate(),
                    );
                });
            });
        });
}
