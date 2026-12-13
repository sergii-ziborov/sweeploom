//! The Settings cards: appearance, power, background and about.

use eframe::egui::{self, RichText};

use super::{field, marks, pane};
use crate::app::SweepLoomApp;
use crate::autostart;
use crate::prefs::{PowerMode, SCALE_CHOICES, ThemeMode};
use crate::theme;
use crate::tray;
use crate::widgets;
use crate::widgets::fit::Tier;

pub(super) fn appearance(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(
        ui,
        tier,
        (marks::APPEARANCE, "settings-appearance"),
        (
            "Appearance",
            "Theme and size apply immediately and are stored in prefs.json.",
        ),
        |ui| {
            field(ui, "Theme", |ui| {
                let mut mode = app.prefs.theme;
                if widgets::segmented_wrap(
                    ui,
                    &mut mode,
                    &[
                        (ThemeMode::Auto, "Auto"),
                        (ThemeMode::Dark, "Dark"),
                        (ThemeMode::Light, "Light"),
                        (ThemeMode::Cyberpunk, "Cyberpunk"),
                    ],
                ) {
                    app.prefs.theme = mode;
                    app.persist_prefs();
                }
            });
            ui.add_space(theme::SM);
            field(ui, "Interface size", |ui| {
                let mut scale = SCALE_CHOICES
                    .iter()
                    .position(|(_, scale)| (app.prefs.ui_scale - *scale).abs() < 0.01)
                    .unwrap_or(usize::MAX);
                let options: Vec<(usize, &str)> = SCALE_CHOICES
                    .iter()
                    .enumerate()
                    .map(|(index, (label, _))| (index, *label))
                    .collect();
                if widgets::segmented_wrap(ui, &mut scale, &options)
                    && let Some((_, value)) = SCALE_CHOICES.get(scale)
                {
                    app.prefs.ui_scale = *value;
                    app.persist_prefs();
                }
            });
        },
    );
}

pub(super) fn power(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(
        ui,
        tier,
        (marks::POWER, "settings-power"),
        (
            "Power",
            "Caps how often SweepLoom samples the machine and walks project folders.",
        ),
        |ui| {
            field(ui, "Limit", |ui| {
                let mut mode = app.prefs.power;
                if widgets::segmented_wrap(
                    ui,
                    &mut mode,
                    &[
                        (PowerMode::Low, "Low"),
                        (PowerMode::Balanced, "Balanced"),
                        (PowerMode::High, "High"),
                    ],
                ) {
                    app.prefs.power = mode;
                    app.persist_prefs();
                }
            });
            ui.add_space(theme::SM);
            widgets::caption(ui, app.prefs.power.summary());
        },
    );
}

pub(super) fn background(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(
        ui,
        tier,
        (marks::TRAY, "settings-tray"),
        (
            "Background",
            "Quiet tray watch: no UI, no network scan, process tables dropped until you open the window.",
        ),
        |ui| {
            if !tray::is_supported() {
                ui.label("Tray is available on Windows and macOS. Closing the window quits.");
                return;
            }
            let mut tray_on = app.prefs.tray_enabled;
            if widgets::check_label(
                ui,
                &mut tray_on,
                "Keep running in the tray when the window closes",
            )
            .changed()
            {
                app.prefs.tray_enabled = tray_on;
                app.sync_tray();
                app.persist_prefs();
                if !tray_on {
                    app.leave_background(ui.ctx());
                }
            }
            if app.prefs.tray_enabled && app.tray.is_none() {
                ui.label("Tray icon could not be created. Closing the window will still quit.");
            }
            tray_style_row(app, ui);
            autostart_row(app, ui);
            crate::watch::settings_row(app, ui);
            metrics_row(app, ui);
        },
    );
}

/// Keep metric history while the window is hidden in the tray.
fn metrics_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut keep = app.prefs.metrics_background;
    let label = "Keep CPU, memory, disk and network history while hidden (one reading a minute)";
    if widgets::check_label(ui, &mut keep, label).changed() {
        app.prefs.metrics_background = keep;
        app.persist_prefs();
    }
}

/// Windows: the tray panel or the classic native menu.
fn tray_style_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    use crate::prefs::TrayStyle;
    if !cfg!(windows) {
        return;
    }
    let mut style = app.prefs.vault.tray_style;
    let options = [(TrayStyle::Panel, "Panel"), (TrayStyle::Native, "Classic")];
    ui.horizontal(|ui| {
        ui.label("Tray menu");
        if widgets::segmented(ui, &mut style, &options) {
            app.prefs.vault.tray_style = style;
            app.persist_prefs();
        }
    });
}

fn autostart_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if autostart::is_supported() {
        let mut auto = autostart::is_enabled();
        if widgets::check_label(ui, &mut auto, "Start SweepLoom in the tray when I sign in")
            .changed()
            && let Err(error) = autostart::set_enabled(auto)
        {
            app.action_message = Some(error);
        }
    } else if crate::edition::STORE {
        widgets::caption(
            ui,
            "To open SweepLoom when you sign in, add it in System Settings → General → Login Items.",
        );
    } else {
        widgets::caption(
            ui,
            "Sign-in autostart is available on Windows. Launch with --tray to start hidden.",
        );
    }
}

pub(super) fn about(app: &SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(
        ui,
        tier,
        (marks::ABOUT, "settings-about"),
        ("About", ""),
        |ui| {
            let line = |ui: &mut egui::Ui, key: &str, value: &str| {
                widgets::row(ui, 20.0, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(148.0, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(RichText::new(key).color(crate::theme::muted(ui)));
                        },
                    );
                    ui.add(egui::Label::new(value).truncate())
                        .on_hover_text(value);
                });
            };
            line(ui, "Version", env!("CARGO_PKG_VERSION"));
            line(ui, "Edition", crate::edition::label());
            line(ui, "Telemetry", "None");
            line(
                ui,
                "License",
                "MPL-2.0 (SweepLoom). Weavatrix crates remain MIT.",
            );
            let home = crate::format::short_path(&app.locations.home);
            line(ui, "Home", &home);
            let config = crate::format::short_path(&app.locations.app_config);
            line(ui, "Config", &config);
            if !crate::edition::STORE {
                if let Some(snapshot) = crate::rewind::live(app).snapshot {
                    let count = snapshot.processes.len().to_string();
                    line(ui, "Observed processes", &count);
                }
                line(ui, "Hidden launch", "sweeploom-gui --tray");
            }
            super::super::settings_about::links(ui, tier);
        },
    );
}
