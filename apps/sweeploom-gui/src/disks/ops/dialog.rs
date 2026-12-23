//! The operation dialog: an `egui::Modal` in the Inspector's look. The form, the before
//! and after bars, what is erased, the checks and the typed confirmation on one page;
//! then the progress and the result. It fits the window; only the log scrolls.

use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, vec2};
use sweeploom_disks::safety_rules::size_text;
use sweeploom_disks::{DiskSnapshot, OpKind, RepairMode, Spot};

use super::forms::{self, Form};
use super::state::{Dialog, Stage};
use super::{parts, progress};
use crate::theme::{self, Tone};

const MAX_WIDTH: f32 = 640.0;

/// What the user did this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Nothing.
    None,
    /// Close the dialog.
    Close,
    /// Run the plan.
    Confirm,
    /// Ask the running operation to stop.
    Cancel,
}

/// The name of what the dialog acts on, with its size and disk.
pub(crate) fn subtitle(snap: Option<&DiskSnapshot>, dialog: &Dialog) -> String {
    let Some(spot) = snap.and_then(|s| forms::spot(s, &dialog.selection)) else {
        return format!("Disk {}", dialog.disk.number);
    };
    match spot {
        Spot::Disk(disk) => format!("Disk {} \u{b7} {}", disk.id.number, disk.model),
        Spot::Partition(disk, part) => format!(
            "{} \u{b7} {} on Disk {}",
            sweeploom_disks::safety::name_of(part),
            size_text(part.extent.size),
            disk.id.number
        ),
        Spot::Free(disk, gap) => format!(
            "Free space \u{b7} {} on Disk {}",
            size_text(gap.size),
            disk.id.number
        ),
    }
}

/// The confirm button's words for the current form.
pub(crate) fn confirm_text(form: &Form) -> &'static str {
    match form.op() {
        OpKind::Check => "Check",
        OpKind::Repair {
            mode: RepairMode::AtRestart,
        } => "Fix at restart",
        OpKind::Repair { .. } => "Fix",
        OpKind::Optimize { .. } => "Optimize",
        OpKind::Format { .. } => "Format",
        OpKind::Delete => "Delete",
        OpKind::NewVolume { .. } => "Create",
        OpKind::Resize { .. } => "Resize",
        OpKind::SetLetter { .. } => "Change letter",
        OpKind::SetLabel { .. } => "Rename",
        OpKind::Analyze => "Analyze",
        OpKind::Clone { .. } => "Clone",
    }
}

/// The partition the dialog acts on, named for the warn box: "E: (Old backup)".
pub(crate) fn target_name(snap: Option<&DiskSnapshot>, dialog: &Dialog) -> String {
    if let OpKind::Clone {
        destination: Some(destination),
    } = dialog.form.op()
        && let Some(disk) =
            snap.and_then(|snap| sweeploom_disks::plan::find_disk(&snap.disks, &destination))
    {
        return format!("Disk {} · {}", disk.id.number, disk.model);
    }
    match snap.and_then(|s| forms::spot(s, &dialog.selection)) {
        Some(Spot::Partition(_, part)) => {
            let name = sweeploom_disks::safety::name_of(part);
            match part.volume.as_ref() {
                Some(v) if !v.letters.is_empty() && !v.label.is_empty() => {
                    format!("{name} ({})", v.label)
                }
                _ => name,
            }
        }
        _ => format!("Disk {}", dialog.disk.number),
    }
}

fn header(ui: &mut egui::Ui, dialog: &Dialog, subtitle: &str, width: f32) -> bool {
    let mut closed = false;
    ui.allocate_ui_with_layout(
        vec2(width, 60.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.add_space(12.0);
                let title = forms::title(dialog.class);
                ui.label(RichText::new(title).size(18.0).strong());
                ui.label(RichText::new(subtitle).size(12.5).color(theme::muted(ui)));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                if dialog.closable() {
                    closed = crate::inspect::close_button(ui).clicked();
                }
            });
        },
    );
    crate::inspect::hairline(ui, ui.min_rect());
    closed
}

/// The form page: controls, bars, warning, checks and the token field.
fn form_body(ui: &mut egui::Ui, dialog: &mut Dialog, name: &str) {
    forms::draw(ui, &mut dialog.form);
    ui.add_space(theme::MD);
    let plan = dialog.plan.clone();
    match &plan {
        Ok(plan) => {
            parts::bars(ui, plan);
            ui.add_space(theme::SM);
            parts::warn_box(ui, plan, name);
            parts::checks(ui, &plan.checks);
            if let Some(token) = &plan.token {
                ui.add_space(theme::MD);
                ui.horizontal(|ui| {
                    let hint = RichText::new(format!("Type {token} to confirm"))
                        .size(12.5)
                        .color(theme::muted(ui));
                    ui.label(hint);
                    ui.add(
                        egui::TextEdit::singleline(&mut dialog.token)
                            .id(egui::Id::new("disks-op-token"))
                            .desired_width(160.0)
                            .char_limit(64)
                            .hint_text(token.as_str()),
                    );
                });
            }
        }
        Err(block) => {
            let color = theme::tone(ui, Tone::Warn);
            ui.add(egui::Label::new(RichText::new(&block.text).size(13.0).color(color)).wrap());
        }
    }
}

/// Draw the dialog and report the user's action.
pub(crate) fn show(
    ctx: &egui::Context,
    dialog: &mut Dialog,
    snap: Option<&DiskSnapshot>,
) -> Action {
    let width = MAX_WIDTH.min(ctx.content_rect().width() - 80.0).max(360.0);
    let subtitle = subtitle(snap, dialog);
    let name = target_name(snap, dialog);
    let locks = matches!(
        dialog.form.op(),
        OpKind::Format { .. }
            | OpKind::Delete
            | OpKind::Repair {
                mode: RepairMode::SpotFix
            }
    );
    let log_height = (ctx.content_rect().height() - 420.0).clamp(60.0, 220.0);
    let mut action = Action::None;
    let modal = egui::Modal::new(egui::Id::new("disks-op-dialog"))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                if header(ui, dialog, &subtitle, width) {
                    action = Action::Close;
                }
                Frame::new()
                    .inner_margin(Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.set_width(width - 40.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        if dialog.stage == Stage::Form {
                            form_body(ui, dialog, &name);
                        } else {
                            progress::body(
                                ui,
                                &dialog.stage,
                                dialog.run.as_ref(),
                                locks,
                                log_height,
                            );
                            if matches!(dialog.stage, Stage::Blocked(_)) {
                                parts::checks(ui, &dialog.checks);
                            }
                        }
                    });
                let footer_action = parts::footer(ui, dialog, width);
                if footer_action != Action::None {
                    action = footer_action;
                }
            });
        });
    // Esc and a click outside close only a dialog with nothing running.
    if modal.should_close() && dialog.closable() && action == Action::None {
        action = Action::Close;
    }
    action
}
