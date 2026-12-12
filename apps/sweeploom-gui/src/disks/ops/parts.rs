//! Pieces of the operation dialog: the before and after bars, the warn box, the checks
//! list and the button row.

use eframe::egui::{self, Align, CornerRadius, Frame, Layout, Margin, RichText, Sense, vec2};
use sweeploom_disks::safety_rules::size_text;
use sweeploom_disks::{Check, Phase, Plan};

use super::dialog::{Action, confirm_text};
use super::state::{Dialog, Stage};
use crate::theme::{self, Tone};
use crate::widgets;

/// Height of a preview bar.
const BAR: f32 = 26.0;
/// The note left of the confirm button.
pub(crate) const PERMISSION_NOTE: &str = "Windows will ask for admin permission.";
/// The disabled button of a running operation that cannot stop safely.
pub(crate) const NO_STOP: &str = "Can't stop safely";

/// The plan erases data.
pub(crate) fn destructive(plan: &Plan) -> bool {
    plan.erases.is_some()
}

/// The before and after bars of the plan, the target outlined.
pub(crate) fn bars(ui: &mut egui::Ui, plan: &Plan) {
    for (name, parts) in [("Before", &plan.before), ("After", &plan.after)] {
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2(46.0, BAR),
                egui::Label::new(RichText::new(name).size(12.0).color(theme::muted(ui))),
            );
            let id = egui::Id::new(("disks-op-bar", name));
            crate::disks::bar::paint_bar(ui, id, parts, BAR, Some(plan.target.extent));
        });
        ui.add_space(4.0);
    }
}

/// What a destructive plan erases, named, in a warn box.
pub(crate) fn warn_text(name: &str, bytes: u64) -> String {
    format!(
        "Everything on {name} is erased: {} of data. This cannot be undone.",
        size_text(bytes)
    )
}

/// The warn box of a destructive plan; nothing otherwise.
pub(crate) fn warn_box(ui: &mut egui::Ui, plan: &Plan, name: &str) {
    let Some(bytes) = plan.erases else {
        return;
    };
    Frame::new()
        .fill(theme::tone_bg(ui, Tone::Warn))
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = RichText::new(warn_text(name, bytes))
                .size(13.0)
                .color(theme::tone(ui, Tone::Warn));
            ui.add(egui::Label::new(text).wrap());
        });
    ui.add_space(theme::SM);
}

/// Every rule the safety table evaluated: passed muted, failed in the warn tone.
pub(crate) fn checks(ui: &mut egui::Ui, list: &[Check]) {
    for check in list {
        ui.horizontal(|ui| {
            let tone = if check.ok { Tone::Ok } else { Tone::Warn };
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 3.5, theme::tone(ui, tone));
            let color = if check.ok {
                theme::muted(ui)
            } else {
                theme::tone(ui, Tone::Warn)
            };
            ui.add(egui::Label::new(RichText::new(&check.text).size(12.5).color(color)).wrap());
        });
    }
}

fn form_buttons(ui: &mut egui::Ui, dialog: &Dialog) -> Action {
    let mut action = Action::None;
    let text = confirm_text(&dialog.form);
    let ready = dialog.confirmable();
    let pressed = if dialog.plan.as_ref().is_ok_and(destructive) {
        widgets::danger_button(ui, text, ready).clicked()
    } else {
        widgets::button(ui, text, ready).clicked()
    };
    let enter = ready && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if pressed || enter {
        action = Action::Confirm;
    }
    if widgets::button(ui, "Cancel", true).clicked() {
        action = Action::Close;
    }
    if dialog.plan.is_ok() {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let note = RichText::new(PERMISSION_NOTE)
                .size(12.0)
                .color(theme::muted(ui));
            ui.label(note);
        });
    }
    action
}

/// The button row of the current stage.
pub(crate) fn footer(ui: &mut egui::Ui, dialog: &Dialog, width: f32) -> Action {
    let mut action = Action::None;
    Frame::new()
        .inner_margin(Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            let size = vec2(width - 40.0, 30.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                match &dialog.stage {
                    Stage::Form => action = form_buttons(ui, dialog),
                    Stage::Waiting => {}
                    Stage::Running => {
                        let run = dialog.run.as_ref();
                        if run.is_some_and(|r| r.cancellable) {
                            let can = run.is_some_and(|r| !r.cancel_sent);
                            if widgets::button(ui, "Cancel", can).clicked() {
                                action = Action::Cancel;
                            }
                        } else if run
                            .is_some_and(|r| matches!(r.phase, Some(Phase::Run | Phase::Verify)))
                        {
                            let _ = widgets::button(ui, NO_STOP, false)
                                .on_disabled_hover_text("Stopping now could damage the volume.");
                        }
                    }
                    _ => {
                        if widgets::apply_button(ui, "Close").clicked() {
                            action = Action::Close;
                        }
                    }
                }
            });
        });
    action
}
