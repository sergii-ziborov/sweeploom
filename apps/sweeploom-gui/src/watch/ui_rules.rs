//! The Rules tab: settings, what Watch can see, the catalog and mutes (spec W.8).

use eframe::egui::{self, Align, Layout, Margin, RichText, vec2};

use super::catalog::{RULES, by_id};
use super::ui_report::files_status;
use super::ui_rules_table::{self as tables, Evt};
use super::ui_rules_text::{NOT_YET, SEEN};
use super::ui_state::RulesPane;
use super::w2_ui;
use super::{Watch, ui_parts};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::{self, fit};

/// Width of the catalog detail beside the table.
const DETAIL_W: f32 = 380.0;
/// Page width from which the detail sits beside the table.
const SPLIT_W: f32 = 900.0;

fn pref_row(app: &mut SweepLoomApp, ui: &mut egui::Ui, tight: bool) -> bool {
    let secs = Watch::interval(&app.prefs).as_secs();
    let room = ui.available_width() >= 700.0;
    let (live, tray) = if tight {
        (
            "Watch while open".to_owned(),
            "Watch from the tray".to_owned(),
        )
    } else {
        (
            format!("Watch while SweepLoom is open (light check every {secs} s)"),
            "Keep watching from the tray (light check every 30 s; no file checks)".to_owned(),
        )
    };
    let mut changed = false;
    let mut flag = |ui: &mut egui::Ui, on: &mut bool, text: &str, hint: &str| {
        let response = widgets::check_label(ui, on, text);
        changed |= response.changed();
        if !hint.is_empty() {
            response.on_hover_text(hint);
        }
    };
    let (mut watch_on, mut tray_on) = (app.prefs.watch_live, app.prefs.watch_background);
    let status = files_status(&app.watch);
    let clear = |app: &mut SweepLoomApp, ui: &mut egui::Ui| clear_controls(app, ui, tight);
    ui.add_enabled_ui(!crate::edition::STORE, |ui| {
        if tight {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                flag(
                    ui,
                    &mut watch_on,
                    &live,
                    &format!(
                        "Watch while SweepLoom is open (light check every {secs} s). {status}."
                    ),
                );
                flag(
                    ui,
                    &mut tray_on,
                    &tray,
                    "Keep watching from the tray (light check every 30 s; no file checks)",
                );
                // The status must stay visible (W.8): short form when the card is narrow.
                let files = status.replace("File checks: ", "Files: ");
                let files = if room {
                    files
                } else {
                    files.split(" (").next().unwrap_or(&files).to_owned()
                };
                ui.label(RichText::new(files).size(12.5).color(theme::muted(ui)))
                    .on_hover_text(status);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| clear(app, ui));
            });
        } else {
            ui.horizontal(|ui| {
                flag(ui, &mut watch_on, &live, "");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(status).size(12.5).color(theme::muted(ui)));
                });
            });
            ui.horizontal(|ui| {
                flag(ui, &mut tray_on, &tray, "");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| clear(app, ui));
            });
        }
    });
    app.prefs.watch_live = watch_on;
    app.prefs.watch_background = tray_on;
    changed
}

fn clear_controls(app: &mut SweepLoomApp, ui: &mut egui::Ui, tight: bool) {
    if app.watch.ui.confirm_clear {
        if widgets::danger_button(ui, "Clear", true).clicked() {
            app.watch.clear_history();
            app.watch.ui.confirm_clear = false;
        }
        if widgets::button(ui, "Cancel", true).clicked() {
            app.watch.ui.confirm_clear = false;
        }
        if !tight {
            widgets::caption(
                ui,
                "Delete alerts and first-seen history? Mutes and rule choices stay.",
            );
        }
    } else if widgets::danger_button(ui, "Clear alert history", !app.watch.is_inert()).clicked() {
        app.watch.ui.confirm_clear = true;
    }
}

fn settings_card(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    // Narrow pages cannot hold the two-row card either.
    let tight = fit::page_tier(ui.ctx()) == fit::Tier::Tight || ui.available_width() < 800.0;
    let mut changed = false;
    widgets::card_frame(ui)
        .inner_margin(Margin::symmetric(14, if tight { 6 } else { 8 }))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            changed = pref_row(app, ui, tight);
            ui.add_enabled_ui(!crate::edition::STORE, |ui| {
                changed |= super::ui_rules_agents::row(ui, &mut app.prefs.watch_agents);
            });
        });
    if changed {
        app.persist_prefs();
    }
}

fn can_see(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let secs = Watch::interval(&app.prefs).as_secs();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(
            RichText::new(format!(
                "Watch looks every {secs} s. Connections and child processes shorter than that are \
                 usually not seen. Each app's open files are checked about once every 8 min. \
                 No alert does not mean safe."
            ))
            .size(12.5)
            .color(theme::muted(ui)),
        );
        if widgets::pointer(ui.link(RichText::new("Details").size(12.5))).clicked() {
            app.watch.ui.can_see = !app.watch.ui.can_see;
        }
    });
}

fn can_see_window(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("What Watch can see")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(560.0);
            egui::Grid::new("watch-can-see")
                .num_columns(3)
                .spacing(vec2(16.0, 8.0))
                .show(ui, |ui| {
                    for title in ["Source", "Seen", "Not seen"] {
                        ui.label(RichText::new(title).strong());
                    }
                    ui.end_row();
                    for (source, seen, not) in SEEN {
                        ui.label(*source);
                        ui.add(egui::Label::new(*seen).wrap());
                        ui.add(egui::Label::new(*not).wrap());
                        ui.end_row();
                    }
                });
            ui.add_space(theme::SM);
            widgets::caption(ui, NOT_YET);
        });
}

fn panes(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let (rules, mutes) = (RULES.len(), app.watch.mutes().len());
    let (a, b) = (format!("Rules {rules}"), format!("Mutes {mutes}"));
    widgets::segmented(
        ui,
        &mut app.watch.ui.pane,
        &[
            (RulesPane::Rules, a.as_str()),
            (RulesPane::Mutes, b.as_str()),
        ],
    );
}

fn rules_block(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32, body: f32) -> Option<Evt> {
    let width = ui.available_width();
    let split = width >= SPLIT_W;
    let bytes = app.net.flows.bytes_available();
    let chosen = app.watch.ui.rule.and_then(by_id);
    let narrow_detail = !split && app.watch.ui.rule_detail && chosen.is_some();
    let mut evt = None;
    let mut back = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::MD;
        if let (true, Some(rule)) = (narrow_detail, chosen) {
            back = tables::detail(ui, rule, vec2(width, height), true);
            w2_ui::rule_settings(ui, rule.id, &mut app.watch);
            return;
        }
        let table_w = if split {
            width - DETAIL_W - theme::MD
        } else {
            width
        };
        let size = vec2(table_w, height);
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            evt = tables::table(ui, &app.watch, bytes, app.watch.ui.rule, body);
        });
        if split {
            let size = vec2(DETAIL_W, height);
            match chosen {
                Some(rule) => {
                    tables::detail(ui, rule, size, false);
                    w2_ui::rule_settings(ui, rule.id, &mut app.watch);
                }
                None => rule_hint(ui, size),
            }
        }
    });
    if back {
        app.watch.ui.rule_detail = false;
    }
    evt
}

fn rule_hint(ui: &mut egui::Ui, size: egui::Vec2) {
    ui_parts::panel(ui, size, |ui, _| {
        ui.add_space(theme::XL);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Pick a rule").size(15.0).strong());
            ui.add_space(theme::XS);
            widgets::caption(
                ui,
                "You will see why it matters, when it is often harmless, and what it cannot see.",
            );
        });
    });
}

/// The Rules tab.
pub(super) fn show(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    settings_card(app, ui);
    if let Some(note) = app.watch.note() {
        ui.add_space(theme::XS);
        widgets::caption(ui, note);
    }
    ui.add_space(theme::SM);
    can_see(app, ui);
    ui.add_space(theme::SM);
    panes(app, ui);
    ui.add_space(theme::SM);
    let pane = app.watch.ui.pane;
    let mut remove = None;
    let evt = fit::trailing(ui, 0.0, |ui, body| {
        let height = ui.available_height();
        match pane {
            RulesPane::Rules => rules_block(app, ui, height, body),
            RulesPane::Mutes => {
                remove = tables::mutes(ui, &app.watch, body);
                None
            }
        }
    });
    match evt {
        Some(Evt::Toggle(rule, on)) => app.watch.set_rule(rule, on),
        Some(Evt::Select(id)) => {
            app.watch.ui.rule = Some(id);
            app.watch.ui.rule_detail = true;
        }
        None => {}
    }
    if let Some(at) = remove {
        app.watch.unmute(at);
    }
    let mut open = app.watch.ui.can_see;
    if open {
        can_see_window(ui.ctx(), &mut open);
    }
    app.watch.ui.can_see = open;
}
