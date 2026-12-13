//! Local-only settings. Telemetry stays off.
//!
//! One column per header tab, at most 720 wide, so every tab fits the page at
//! the smallest tier without scrolling.

use eframe::egui::{self, RichText};

use crate::app::SweepLoomApp;
use crate::theme;
use crate::top_tabs::SettingsView;
use crate::widgets;
use crate::widgets::fit::{self, Tier};

#[path = "settings_fill.rs"]
mod fill;
#[path = "settings_marks.rs"]
mod marks;
#[path = "settings_panes.rs"]
mod panes;
#[path = "settings_timeline.rs"]
mod timeline;

/// Widest the column grows.
const MAX_WIDTH: f32 = 720.0;

pub fn ui_settings(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let tier = fit::page_tier(ui.ctx());
    let width = ui.available_width().min(MAX_WIDTH);
    let pad = ((ui.available_width() - width) / 2.0 - ui.spacing().item_spacing.x).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = if tier == Tier::Tight { 3.0 } else { 8.0 };
            match super::settings_tabs::shown(app.settings_view) {
                SettingsView::Appearance => {
                    panes::appearance(app, ui, tier);
                    panes::power(app, ui, tier);
                    timeline::pane(app, ui, tier);
                }
                SettingsView::Background => {
                    crate::folder_access_ui::settings(app, ui);
                    panes::background(app, ui, tier);
                }
                SettingsView::QuickFill => fill::section(app, ui, tier),
                SettingsView::Vault => super::settings_vault(app, ui, tier),
                SettingsView::DriveSync => crate::drives::settings(app, ui, tier),
                SettingsView::About => {
                    panes::about(app, ui, tier);
                    super::settings_about::edition(ui);
                }
            }
        });
    });
}

/// A titled card. The smallest tier drops the icon and moves the description
/// into a help mark next to the title.
fn pane(
    ui: &mut egui::Ui,
    tier: Tier,
    (icon, id): (&'static [u8], &str),
    (title, hint): (&str, &str),
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    widgets::card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if tier == Tier::Tight {
            widgets::row(ui, 20.0, |ui| {
                ui.label(RichText::new(title).size(16.0).strong());
                if !hint.is_empty() {
                    widgets::info_mark(ui, hint);
                }
            });
            ui.add_space(theme::SM);
        } else {
            header(ui, (icon, id), (title, hint));
            ui.add_space(theme::MD);
        }
        add_contents(ui);
    });
    ui.add_space(if tier == Tier::Tight {
        theme::SM
    } else {
        theme::MD
    });
}

fn header(ui: &mut egui::Ui, (icon, id): (&'static [u8], &str), (title, hint): (&str, &str)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        crate::brand::paint_png(ui, id, icon, 40.0);
        let rest = (ui.available_width() - 12.0).max(40.0);
        ui.vertical(|ui| {
            ui.set_width(rest);
            ui.label(RichText::new(title).size(16.0).strong());
            if !hint.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(hint).size(12.5).color(theme::muted(ui))).wrap(),
                );
            }
        });
    });
}

/// A muted label over a control.
fn field(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(label).size(13.0).color(theme::muted(ui)));
    ui.add_space(theme::XS / 2.0);
    add(ui);
}
