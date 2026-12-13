//! The folders (jobs) list of a drive (B.7).

use eframe::egui::{self, Align, Align2, Layout, Rect, RichText, Sense, UiBuilder, vec2};
use sweeploom_drivesync::{DriveConfig, Job, Mode, Source};

use super::DriveRow;
use super::ui_tab::{Act, View};
use crate::theme::{self, Tone};
use crate::widgets;

pub(super) use super::acts::{add_drive, apply, set_lock};

/// Height of one folder row.
const ROW_H: f32 = 40.0;

/// The second line of a folder: where it comes from and where it goes.
pub(super) fn job_sub(job: &Job) -> String {
    match &job.source {
        Source::Folder(path) => format!("{} \u{203a} {}", path.display(), job.target),
        Source::Vault => "encrypted vault file \u{203a} .sweeploom-sync".to_owned(),
    }
}

/// "Copy" or "Mirror".
pub(super) fn mode_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Copy => "Copy",
        Mode::Mirror => "Mirror",
    }
}

/// The scrolling list of folders.
pub(super) fn list(
    ui: &mut egui::Ui,
    view: &View,
    drive: &DriveConfig,
    row: &DriveRow,
    acts: &mut Vec<Act>,
) {
    super::scroll::boxed(ui, "sync-jobs", None, [false, false], |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if drive.jobs.is_empty() {
            widgets::caption(
                ui,
                "No folders yet. Choose Add folder to copy a folder onto this drive.",
            );
        }
        for job in &drive.jobs {
            job_row(ui, view, row, job, acts);
        }
    });
}

fn job_row(ui: &mut egui::Ui, view: &View, row: &DriveRow, job: &Job, acts: &mut Vec<Act>) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if response.hovered() {
        let fill = theme::lerp(egui::Color32::TRANSPARENT, theme::inset(ui), 0.6);
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    let ink = if job.enabled {
        ui.visuals().text_color()
    } else {
        theme::muted(ui)
    };
    let left = rect.left() + 8.0;
    let text_rect = Rect::from_min_max(
        egui::pos2(left, rect.top()),
        egui::pos2(rect.right() - 100.0, rect.bottom()),
    );
    let clip = ui.painter().with_clip_rect(text_rect);
    let title = egui::FontId::proportional(13.5);
    clip.text(
        egui::pos2(left, rect.top() + 13.0),
        Align2::LEFT_CENTER,
        &job.name,
        title,
        ink,
    );
    let sub = egui::FontId::proportional(12.0);
    let muted = theme::muted(ui);
    clip.text(
        egui::pos2(left, rect.top() + 29.0),
        Align2::LEFT_CENTER,
        job_sub(job),
        sub,
        muted,
    );
    let tail = Rect::from_min_max(egui::pos2(rect.right() - 100.0, rect.top()), rect.max);
    let layout = Layout::right_to_left(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(tail).layout(layout), |ui| {
        job_menu(ui, view, row, job, acts);
        let (label, tone) = if job.enabled {
            (mode_text(job.mode), Tone::Neutral)
        } else {
            ("Off", Tone::Muted)
        };
        widgets::pill(ui, label, tone);
    });
    if widgets::pointer(response).clicked() {
        acts.push(Act::EditJob(row.id.clone(), job.id.clone()));
    }
}

fn job_menu(ui: &mut egui::Ui, view: &View, row: &DriveRow, job: &Job, acts: &mut Vec<Act>) {
    let id = row.id.clone();
    let has_report = view.last.iter().any(|run| run.job == job.id);
    ui.menu_button(RichText::new("\u{2026}").size(15.0), |ui| {
        let mut pick = |ui: &mut egui::Ui, text: &str, on: bool, act: Act| {
            if ui.add_enabled(on, egui::Button::new(text)).clicked() {
                acts.push(act);
                ui.close();
            }
        };
        pick(
            ui,
            "Edit\u{2026}",
            true,
            Act::EditJob(id.clone(), job.id.clone()),
        );
        pick(
            ui,
            "Preview\u{2026}",
            row.present && row.sure,
            Act::PreviewJob(id.clone(), job.id.clone()),
        );
        let report = Act::Report(id.clone(), Some(job.id.clone()));
        pick(ui, "Last report\u{2026}", has_report, report);
        let (text, next) = if job.enabled {
            ("Turn off", false)
        } else {
            ("Turn on", true)
        };
        pick(ui, text, true, Act::JobOn(id.clone(), job.id.clone(), next));
        pick(
            ui,
            "Remove\u{2026}",
            true,
            Act::AskRemoveJob(id, job.id.clone()),
        );
    });
}
