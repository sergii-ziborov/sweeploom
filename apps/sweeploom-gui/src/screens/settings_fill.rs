//! Settings pane for Quick fill: the hotkey and how it behaves.

use eframe::egui::{self, TextEdit};

use super::{field, marks, pane};
use crate::app::SweepLoomApp;
use crate::quick_fill;
use crate::widgets;
use crate::widgets::fit::Tier;

pub(super) fn section(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(
        ui,
        tier,
        (marks::TRAY, "settings-fill"),
        (
            "Quick fill",
            "Type a vault login into the window in front with one hotkey, in apps and browsers.",
        ),
        |ui| {
            if !quick_fill::available() {
                ui.label("Quick fill is available in the open-source Windows and macOS builds.");
                return;
            }
            enable(app, ui);
            if app.prefs.quick_fill {
                hotkey(app, ui);
                options(app, ui);
            }
            widgets::caption(
                ui,
                "Click into the username field, press the hotkey. SweepLoom types the username, Tab, the password.",
            );
        },
    );
}

fn enable(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut on = app.prefs.quick_fill;
    if widgets::check_label(ui, &mut on, "Quick fill hotkey").changed() {
        app.prefs.quick_fill = on;
        app.quick_fill.sync(ui.ctx(), &app.prefs);
        app.persist_prefs();
    }
    ui.add_space(6.0);
}

fn hotkey(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    field(ui, "Hotkey", |ui| {
        ui.horizontal(|ui| {
            let edit = ui.add(
                TextEdit::singleline(&mut app.quick_fill.hotkey_text)
                    .desired_width(180.0)
                    .hint_text("Ctrl+Alt+P"),
            );
            let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if widgets::button(ui, "Apply", true).clicked() || enter {
                let ctx = ui.ctx().clone();
                if app.quick_fill.apply_hotkey(&ctx, &mut app.prefs) {
                    app.persist_prefs();
                }
            }
        });
        if let Some(error) = app.quick_fill.hotkey.error() {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if let Some(label) = app.quick_fill.hotkey.label() {
            widgets::caption(ui, format!("Registered: {label}"));
        }
    });
}

fn options(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut single = app.prefs.fill_single_directly;
    if widgets::check_label(
        ui,
        &mut single,
        "Fill at once when exactly one login matches",
    )
    .changed()
    {
        app.prefs.fill_single_directly = single;
        app.persist_prefs();
    }
    let mut meter = app.prefs.tray_meter;
    if widgets::check_label(ui, &mut meter, "Live meter in the tray while hidden").changed() {
        app.prefs.tray_meter = meter;
        app.persist_prefs();
    }
    widgets::caption(
        ui,
        "Off keeps SweepLoom fully idle while hidden. The hotkey still works.",
    );
    ui.add_space(6.0);
}
