//! The controls of the Timeline card and the three ways to lay them out:
//! five rows when there is room, three two-up rows, or a single row with a
//! "More" popup for the windows where Appearance and Power leave little height.

use eframe::egui::{self, RichText};
use sweeploom_rewind::ClearReason;

use super::{short, summary};
use crate::app::SweepLoomApp;
use crate::prefs_rewind::{RewindCap, RewindWindow, TrayMode};
use crate::theme;
use crate::widgets;

/// Width of the label column in the five-row form.
const LABEL_W: f32 = 112.0;

/// The controls of the card.
#[derive(Clone, Copy)]
enum Ctl {
    OnOff,
    Keep,
    Limit,
    Tray,
}

/// A muted label.
fn label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(theme::muted(ui)));
}

/// On or Off. Off clears the timeline and stops recording.
fn on_off(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut on = app.prefs.rewind.enabled;
    let changed = widgets::segmented(ui, &mut on, &[(true, "On"), (false, "Off")]);
    app.prefs.rewind.enabled = on;
    changed
}

fn control(app: &mut SweepLoomApp, ui: &mut egui::Ui, ctl: Ctl) -> bool {
    let prefs = &mut app.prefs.rewind;
    match ctl {
        Ctl::OnOff => on_off(app, ui),
        Ctl::Keep => {
            let options = RewindWindow::ALL.map(|window| (window, window.label()));
            widgets::segmented(ui, &mut prefs.window, &options)
        }
        Ctl::Limit => {
            let options = RewindCap::ALL.map(|cap| (cap, cap.label()));
            widgets::segmented(ui, &mut prefs.cap, &options)
        }
        Ctl::Tray => {
            let options = [
                (TrayMode::Keep, "Keep recording"),
                (TrayMode::Clear, "Clear"),
            ];
            widgets::segmented(ui, &mut prefs.tray, &options)
        }
    }
}

/// The bar toggle and Clear.
fn bar(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut show = app.prefs.rewind.show_bar;
    let changed = widgets::check_label(ui, &mut show, "Show the timeline bar").changed();
    app.prefs.rewind.show_bar = show;
    if widgets::button(ui, "Clear timeline", app.prefs.rewind.enabled).clicked() {
        crate::rewind::clear(app, ClearReason::User);
    }
    changed
}

/// One 28-px row: a muted label in its column, then the control.
fn row(app: &mut SweepLoomApp, ui: &mut egui::Ui, (text, ctl): (&str, Ctl)) -> bool {
    widgets::row(ui, 28.0, |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_W, 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| label(ui, text),
        );
        control(app, ui, ctl)
    })
}

/// Two labelled controls on one 28-px row.
fn pair(app: &mut SweepLoomApp, ui: &mut egui::Ui, items: [(&str, Ctl); 2]) -> bool {
    widgets::row(ui, 28.0, |ui| {
        let mut changed = false;
        for (index, (text, ctl)) in items.into_iter().enumerate() {
            if index > 0 {
                ui.add_space(theme::SM);
            }
            label(ui, text);
            changed |= control(app, ui, ctl);
        }
        changed
    })
}

/// Five rows and the summary line.
pub(super) fn full(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut changed = row(app, ui, ("Timeline", Ctl::OnOff));
    changed |= row(app, ui, ("Keep", Ctl::Keep));
    changed |= row(app, ui, ("Memory limit", Ctl::Limit));
    changed |= widgets::row(ui, 28.0, |ui| {
        ui.add_space(LABEL_W);
        bar(app, ui)
    });
    changed |= row(app, ui, ("In the tray", Ctl::Tray));
    let caption = if app.prefs.rewind.enabled {
        summary(app)
    } else {
        "Off: nothing is recorded.".to_owned()
    };
    widgets::caption(ui, caption);
    changed
}

/// Three two-up rows; the short usage line shares the last one.
pub(super) fn compact(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut changed = pair(app, ui, [("Timeline", Ctl::OnOff), ("Keep", Ctl::Keep)]);
    changed |= pair(
        app,
        ui,
        [("Memory limit", Ctl::Limit), ("In the tray", Ctl::Tray)],
    );
    changed |= widgets::row(ui, 28.0, |ui| {
        let changed = bar(app, ui);
        let text = short(app);
        let ink = theme::muted(ui);
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(ink)).truncate());
        changed
    });
    changed
}

/// One row, and a "More" button that opens the rest in a popup.
pub(super) fn mini(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    let more = widgets::row(ui, 28.0, |ui| {
        label(ui, "Timeline");
        changed |= on_off(app, ui);
        ui.add_space(theme::SM);
        label(ui, "Keep");
        changed |= control(app, ui, Ctl::Keep);
        widgets::button(ui, "More\u{2026}", true)
    });
    egui::Popup::from_toggle_button_response(&more)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(420.0);
            changed |= pair(
                app,
                ui,
                [("Memory limit", Ctl::Limit), ("In the tray", Ctl::Tray)],
            );
            changed |= widgets::row(ui, 28.0, |ui| bar(app, ui));
            widgets::caption(ui, summary(app));
        });
    changed
}

/// Worker trouble: reduced detail, or a stop with a Restart button.
pub(super) fn status(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(usage) = app.timeline_usage() else {
        return;
    };
    if usage.error {
        widgets::row(ui, 28.0, |ui| {
            widgets::caption(ui, "Timeline stopped after an internal error.");
            if widgets::button(ui, "Restart timeline", true).clicked() {
                app.timeline_restart();
            }
        });
    } else if usage.thinned {
        widgets::caption(ui, "Timeline detail reduced to keep up");
    }
}
