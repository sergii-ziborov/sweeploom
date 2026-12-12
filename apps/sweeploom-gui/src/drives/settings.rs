//! Settings › Drive Sync: two panes, Syncing and Key drives (E.1, E.2).

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

use super::ui_drive::{LOCK_NOTICE, toggle};
use super::ui_jobs;
use super::{DriveId, DriveRow};
use crate::app::SweepLoomApp;
use crate::os_words;
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::fit::Tier;

/// Choices of "Keep archived versions for", in days.
const KEEP_DAYS: [u32; 4] = [7, 30, 90, 365];

/// Settings › Drive Sync.
pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    pane(ui, tier, "Syncing", |ui| syncing(app, ui));
    if cfg!(windows) {
        pane(ui, tier, "Key drives", |ui| key_drives(app, ui));
    }
}

/// A titled card, as the other Settings tabs draw them.
fn pane(ui: &mut egui::Ui, tier: Tier, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    widgets::card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.spacing_mut().interact_size.y = 24.0;
        widgets::row(ui, 20.0, |ui| {
            ui.label(RichText::new(title).size(16.0).strong());
        });
        add(ui);
    });
    ui.add_space(if tier == Tier::Tight {
        theme::SM
    } else {
        theme::MD
    });
}

fn syncing(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let prefs = &mut app.prefs.vault;
    let mut changed = false;
    if let Some(on) = toggle(
        ui,
        prefs.drives_auto,
        "Start Drive Sync when a configured drive is connected",
        true,
        0.0,
    ) {
        prefs.drives_auto = on;
        changed = true;
    }
    if let Some(on) = toggle(
        ui,
        prefs.drives_low_priority,
        "Low-priority disk I/O while syncing",
        true,
        0.0,
    ) {
        prefs.drives_low_priority = on;
        changed = true;
    }
    changed |= keep_days(ui, &mut prefs.drives_keep_days);
    if changed {
        app.persist_prefs();
    }
}

/// "30 days" or "1 year".
pub(super) fn days_text(days: u32) -> String {
    match days {
        365 => "1 year".to_owned(),
        1 => "1 day".to_owned(),
        n => format!("{n} days"),
    }
}

fn keep_days(ui: &mut egui::Ui, days: &mut u32) -> bool {
    let mut changed = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 24.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label("Keep archived versions for");
            egui::ComboBox::from_id_salt("sync-keep-days")
                .width(96.0)
                .selected_text(days_text(*days))
                .show_ui(ui, |ui| {
                    for choice in KEEP_DAYS {
                        changed |= ui
                            .selectable_value(days, choice, days_text(choice))
                            .changed();
                    }
                });
        },
    );
    changed
}

fn key_drives(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut changed = false;
    let prefs = &mut app.prefs.vault;
    let master_text = format!("Allow key drives to lock {}", os_words::this_device());
    ui.horizontal(|ui| {
        if let Some(on) = toggle(ui, prefs.lock_master, &master_text, true, 0.0) {
            prefs.lock_master = on;
            changed = true;
        }
        widgets::info_mark(ui, LOCK_NOTICE);
    });
    if let Some(on) = toggle(
        ui,
        prefs.lock_skip_safe_remove,
        "Don't lock when I use Safely Remove Hardware",
        prefs.lock_master,
        0.0,
    ) {
        prefs.lock_skip_safe_remove = on;
        changed = true;
    }
    if let Some(on) = toggle(
        ui,
        prefs.lock_test_mode,
        "Test mode: show a notice instead of locking",
        prefs.lock_master,
        0.0,
    ) {
        prefs.lock_test_mode = on;
        changed = true;
    }
    if changed {
        app.persist_prefs();
    }
    drive_list(app, ui);
}

fn drive_list(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let rows = app.drives.rows();
    let master = app.prefs.vault.lock_master;
    let mut arm = Vec::new();
    let mut simulate = None;
    // The list takes what is left: the simulation line, the button, the card padding and the gap
    // under the card come after it. Two rows at least.
    let height = (ui.available_height() - (28.0 + 18.0 + 3.0 * 8.0 + 16.0 + 12.0 + 2.0)).max(56.0);
    widgets::fit::mark_trailing(ui.ctx(), height);
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_min_height(height);
        ui.set_max_height(height);
        super::scroll::boxed(ui, "sync-key-drives", None, [false, false], |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if rows.is_empty() {
                widgets::caption(ui, "No drive is set up yet.");
            }
            for row in &rows {
                key_row(
                    ui,
                    row,
                    app.drives.is_armed(&row.id),
                    master,
                    &mut arm,
                    &mut simulate,
                );
            }
        });
    });
    if let Some(text) = &app.drives.ui.simulation {
        let tone = if text.contains("no lock") {
            Tone::Muted
        } else {
            Tone::Caution
        };
        ui.label(RichText::new(text).size(12.5).color(theme::tone(ui, tone)));
    } else {
        ui.add_space(18.0);
    }
    if widgets::button(ui, "Manage in Vault \u{203a} Drive Sync", true).clicked() {
        app.go(crate::nav::Dest::VaultView(
            crate::top_tabs::VaultView::Sync,
        ));
    }
    for (id, on) in arm {
        ui_jobs::set_lock(&mut app.drives, &id, on);
    }
    if let Some(id) = simulate {
        let text = simulation(&app.drives, &id, master);
        app.drives.ui.simulation = Some(text);
    }
}

fn key_row(
    ui: &mut egui::Ui,
    row: &DriveRow,
    armed: bool,
    master: bool,
    arm: &mut Vec<(DriveId, bool)>,
    simulate: &mut Option<DriveId>,
) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            let name_width = (width - 210.0).max(60.0);
            ui.allocate_ui_with_layout(
                vec2(name_width, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(egui::Label::new(&row.name).truncate().sense(Sense::hover()));
                },
            );
            if let Some(on) = toggle(ui, armed, "Armed", master, 0.0) {
                arm.push((row.id.clone(), on));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, "Simulate\u{2026}", armed && master).clicked() {
                    *simulate = Some(row.id.clone());
                }
            });
        },
    );
}

/// What removing the drive would do, in a sentence. Never locks anything.
pub(super) fn simulation(drives: &super::Drives, id: &DriveId, master: bool) -> String {
    let armed = drives.is_armed(id);
    let why = if !master {
        Some("key drives are switched off above")
    } else if !armed {
        Some("this drive is not armed")
    } else {
        None
    };
    match why {
        Some(why) => format!("Simulation: no lock \u{2014} {why}."),
        None => "Simulation: this PC would lock (signal: drive removal).".to_owned(),
    }
}
