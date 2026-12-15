//! The job editor modal (560 x 430): two columns of fields, the first-job warning and Save (B.7).

use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, RichText, vec2};
use sweeploom_drivesync::{ConflictRule, DriveSyncConfig, Mode};

use super::ui_tab::{Act, Flow};
use crate::theme::{self, Tone};
use crate::widgets;

pub(super) use super::editor_model::{Editor, Problems};
pub(super) use super::ui_modal::{AddDrive, add, modal, sections};

/// Under a folder job's source: the vault file is never copied by one (it can hold the Windows
/// Hello unlock data); the Vault job copies it without that.
pub(super) const VAULT_NOTE: &str =
    "Vault files (vault.slv*.json) are never copied here. Use a Vault job for the vault.";

/// A muted label over a control.
fn label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
}

fn problem(ui: &mut egui::Ui, text: Option<&str>) {
    if let Some(text) = text {
        let color = theme::tone(ui, Tone::Warn);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
    }
}

/// The job editor modal.
pub(super) fn editor(ctx: &egui::Context, ed: &mut Editor, _cfg: &DriveSyncConfig) -> Flow {
    ed.poll_picker(ctx);
    let title = if ed.original.is_some() {
        "Edit folder"
    } else {
        "Add folder"
    };
    let ok = ed.can_save();
    let (mut save, mut cancel) = (false, false);
    let closed = modal(
        ctx,
        "drive-sync-editor",
        title,
        vec2(560.0, 430.0),
        |ui, size| {
            sections(
                ui,
                size,
                |ui| fields(ui, ed),
                |ui| {
                    save = ui
                        .add_enabled(ok, egui::Button::new(RichText::new("Save").strong()))
                        .clicked();
                    cancel = widgets::button(ui, "Cancel", true).clicked();
                },
            );
        },
    );
    if save && ed.can_save() {
        Flow::Do(Act::SaveJob(ed.drive.clone(), Box::new(ed.to_job())))
    } else if closed || cancel {
        Flow::Close
    } else {
        Flow::Open
    }
}

fn fields(ui: &mut egui::Ui, ed: &mut Editor) {
    let width = ui.available_width();
    let left = (width * 0.5 - 6.0).floor();
    let problems = ed.problems();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.allocate_ui_with_layout(vec2(left, 300.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            left_column(ui, ed, &problems);
        });
        ui.allocate_ui_with_layout(
            vec2(width - left - 12.0, 300.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                right_column(ui, ed, &problems);
            },
        );
    });
}

fn left_column(ui: &mut egui::Ui, ed: &mut Editor, problems: &Problems) {
    label(ui, "Source");
    let mut vault = ed.vault;
    let options = [(false, "Folder"), (true, "Vault (encrypted file)")];
    if widgets::segmented(ui, &mut vault, &options) && (!vault || !ed.other_vault) {
        ed.vault = vault;
    }
    if !ed.vault {
        source_row(ui, ed);
    }
    problem(ui, problems.source.as_deref());
    if let Some(note) = &ed.picker_note {
        problem(ui, Some(note));
    }
    if ed.vault {
        return;
    }
    widgets::caption(ui, VAULT_NOTE);
    label(ui, "Folder name on the drive");
    ui.add(egui::TextEdit::singleline(&mut ed.target).desired_width(f32::INFINITY));
    problem(ui, problems.target.as_deref());
    label(ui, "Name");
    ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(f32::INFINITY));
    if ed.warn {
        warning_card(ui, ed);
    }
}

fn source_row(ui: &mut egui::Ui, ed: &mut Editor) {
    ui.horizontal(|ui| {
        let can_pick = !crate::edition::STORE && (cfg!(windows) || cfg!(target_os = "macos"));
        let room = ui.available_width() - if can_pick { 84.0 } else { 0.0 };
        ui.add(
            egui::TextEdit::singleline(&mut ed.folder)
                .desired_width(room)
                .hint_text("Folder to copy"),
        );
        if can_pick && ed.picking.is_none() && widgets::button(ui, "Choose\u{2026}", true).clicked()
        {
            let start = Some(PathBuf::from(&ed.folder)).filter(|p| p.is_dir());
            ed.picking =
                crate::edition::pick_folder_async("Choose a folder to sync", start.as_deref());
        }
    });
    if ed.picking.is_some() {
        widgets::caption(ui, "Choosing a folder\u{2026}");
    }
}

fn warning_card(ui: &mut egui::Ui, ed: &mut Editor) {
    let text = "This drive is not protected by BitLocker. Anyone who finds it can read the folders copied onto it.";
    egui::Frame::new()
        .fill(theme::tone_bg(ui, Tone::Caution))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let color = theme::tone(ui, Tone::Caution);
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
            widgets::check_label(ui, &mut ed.understood, "I understand");
        });
}

fn right_column(ui: &mut egui::Ui, ed: &mut Editor, problems: &Problems) {
    if ed.vault {
        widgets::caption(
            ui,
            "The encrypted vault file is copied into .sweeploom-sync\\vault with the time in its name. Old copies are thinned out; the newest ones always stay.",
        );
        return;
    }
    label(ui, "Mode");
    widgets::segmented(
        ui,
        &mut ed.mode,
        &[(Mode::Copy, "Copy"), (Mode::Mirror, "Mirror")],
    );
    let about = match ed.mode {
        Mode::Copy => "Adds and updates files. Never deletes anything on the drive.",
        Mode::Mirror => {
            "Also moves files you removed to a dated archive on the drive. Needs a preview first."
        }
    };
    widgets::caption(ui, about);
    label(ui, "Conflicts");
    let options = [
        (ConflictRule::KeepBoth, "Keep both"),
        (ConflictRule::SourceWins, "Source wins"),
        (ConflictRule::Skip, "Skip"),
    ];
    widgets::segmented_wrap(ui, &mut ed.conflict, &options);
    let mirror = ed.mode == Mode::Mirror;
    if let Some(on) = super::ui_drive::toggle(
        ui,
        ed.keep || mirror,
        "Keep previous versions",
        !mirror,
        0.0,
    ) {
        ed.keep = on;
    }
    widgets::check_label(ui, &mut ed.verify, "Verify copies (slower)");
    widgets::check_label(ui, &mut ed.cloud, "Download cloud files first");
    label(ui, "Skip (one pattern per line)");
    super::scroll::boxed(ui, "sync-excludes", Some(104.0), [false, true], |ui| {
        // The scroll bar and the field's own margin sit inside the column, not past it.
        let width = ui.available_width() - 20.0;
        ui.add(
            egui::TextEdit::multiline(&mut ed.excludes)
                .desired_rows(6)
                .desired_width(width),
        );
    });
    problem(ui, problems.excludes.as_deref());
}
