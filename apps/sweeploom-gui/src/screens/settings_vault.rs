//! Settings › Vault: two panes that fit 620 x 512 without scrolling (E.1). Multi-choice values are
//! 24-pt combo rows, descriptions sit behind `(?)`, and every change is saved at once.

use eframe::egui::{self, RichText};

use crate::app::SweepLoomApp;
use crate::os_words;
use crate::theme;
use crate::widgets;
use crate::widgets::fit::Tier;

const IDLE: [(u32, &str); 6] = [
    (5, "5 minutes"),
    (15, "15 minutes"),
    (30, "30 minutes"),
    (60, "1 hour"),
    (240, "4 hours"),
    (0, "Never"),
];
const CLIP: [(u32, &str); 3] = [(10, "10 seconds"), (30, "30 seconds"), (90, "90 seconds")];
const REVEAL: [(u32, &str); 3] = [(10, "10 seconds"), (20, "20 seconds"), (60, "60 seconds")];
const OLD: [(u32, &str); 4] = [
    (183, "6 months"),
    (365, "1 year"),
    (730, "2 years"),
    (0, "Never"),
];

/// A titled card with the hint behind a `(?)`.
fn pane(
    ui: &mut egui::Ui,
    tier: Tier,
    (title, hint): (&str, &str),
    add: impl FnOnce(&mut egui::Ui),
) {
    widgets::card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        widgets::row(ui, 20.0, |ui| {
            ui.label(RichText::new(title).size(16.0).strong());
            if !hint.is_empty() {
                widgets::info_mark(ui, hint);
            }
        });
        ui.add_space(if tier == Tier::Tight { 4.0 } else { theme::XS });
        add(ui);
    });
}

/// "Label [value ▾]" in a 24-pt row. True when the value changed.
fn combo(ui: &mut egui::Ui, label: &str, value: &mut u32, options: &[(u32, &str)]) -> bool {
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map_or_else(|| format!("{value}"), |(_, text)| (*text).to_owned());
    let mut changed = false;
    widgets::row(ui, 24.0, |ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(label)
                .selected_text(current)
                .width(130.0)
                .show_ui(ui, |ui| {
                    for (v, text) in options {
                        changed |= ui.selectable_value(value, *v, *text).changed();
                    }
                });
        });
    });
    changed
}

/// A check row with a `(?)`. True when toggled.
fn check(ui: &mut egui::Ui, on: &mut bool, label: &str, hint: &str) -> bool {
    widgets::row(ui, 24.0, |ui| {
        let changed = widgets::check_label(ui, on, label).changed();
        if !hint.is_empty() {
            widgets::info_mark(ui, hint);
        }
        changed
    })
}

/// The Vault settings page.
pub(crate) fn settings_vault(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    let mut save = false;
    pane(
        ui,
        tier,
        (
            "Locking & unlock",
            "When the vault locks itself, and how it opens.",
        ),
        |ui| {
            if combo(
                ui,
                "Auto-lock after",
                &mut app.prefs.vault.vault_idle_min,
                &IDLE,
            ) {
                save = true;
                app.vault.renew_idle(app.prefs.vault.vault_idle_min);
            }
            let prefs = &mut app.prefs.vault;
            if cfg!(windows) {
                let label = format!("Lock when {}", os_words::os_lock());
                let hint = "The vault locks at once, even while a dialog is open.";
                save |= check(ui, &mut prefs.vault_lock_on_os_lock, &label, hint);
            }
            let hint = "Off keeps MCP workflows working while the window is closed to the tray.";
            save |= check(
                ui,
                &mut prefs.vault_lock_on_quit,
                "Lock when SweepLoom quits",
                hint,
            );
            hello_row(app, ui);
            buttons(app, ui);
        },
    );
    pane(
        ui,
        tier,
        (
            "Passwords & screen",
            "Clipboard, reveal time and screen capture.",
        ),
        |ui| {
            let prefs = &mut app.prefs.vault;
            save |= combo(ui, "Clear clipboard after", &mut prefs.vault_clip_s, &CLIP);
            save |= combo(
                ui,
                "Hide revealed secrets after",
                &mut prefs.vault_reveal_s,
                &REVEAL,
            );
            if cfg!(windows) {
                let hint =
                    "While a secret is shown, screenshots and screen sharing see a black window.";
                save |= check(
                    ui,
                    &mut prefs.vault_capture_guard,
                    "Hide SweepLoom from screen capture",
                    hint,
                );
            }
            save |= combo(
                ui,
                "Warn about passwords older than",
                &mut prefs.vault_old_days,
                &OLD,
            );
            let hint = "Off: MCP tools see names, kinds, categories and tags only. On adds item titles, which can be personal.";
            save |= check(
                ui,
                &mut prefs.vault_mcp_titles,
                "Let MCP tools see item titles",
                hint,
            );
        },
    );
    if save {
        app.prefs.vault.sanitize();
        app.persist_prefs();
    }
    note(app, ui);
    super::vault::draw_dialogs(app, ui.ctx());
}

fn hello_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if !cfg!(windows) {
        passkey_row(app, ui);
        return;
    }
    if app.vault.hello_supported() != Some(true) {
        return;
    }
    let slot = app.vault.hello_slot();
    let unlocked = app.vault.is_unlocked();
    widgets::row(ui, 28.0, |ui| {
        ui.label("Windows Hello");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if slot { "Remove" } else { "Set up" };
            let tip = "A Hello PIN is weaker than a long passphrase. The passphrase still opens the vault.";
            let button = widgets::button(ui, label, unlocked && !app.vault.busy())
                .on_hover_text(tip)
                .on_disabled_hover_text("Unlock the vault first.");
            if button.clicked() {
                app.vault.set_hello(ui.ctx(), !slot);
            }
        });
    });
}

/// macOS (not the App Store edition): bind the Touch ID or passkey unlock sheet.
fn passkey_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(name) = os_words::biometric() else {
        return;
    };
    let unlocked = app.vault.is_unlocked();
    widgets::row(ui, 28.0, |ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = widgets::button(ui, "Set up", unlocked && !app.vault.busy())
                .on_disabled_hover_text("Unlock the vault first.");
            if button.clicked() {
                app.vault.bind_prf(ui.ctx());
            }
        });
    });
}

fn buttons(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::row(ui, 28.0, |ui| {
        let unlocked = app.vault.is_unlocked();
        if widgets::button(ui, "Change passphrase\u{2026}", unlocked)
            .on_disabled_hover_text("Unlock the vault first.")
            .clicked()
        {
            app.vault.ask_passphrase();
        }
        if widgets::button(ui, "Vault folder\u{2026}", !app.vault.busy()).clicked() {
            let grant = crate::edition::STORE
                .then(|| app.grant_folder(None).into_iter().next())
                .flatten();
            app.vault.change_folder(grant);
        }
    });
}

/// The vault folder and the upgrade note.
fn note(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let folder = app.vault.folder_text();
    if !folder.is_empty() {
        widgets::caption(ui, format!("Vault folder: {folder}"));
    }
    if let Some(text) = app.vault.upgrade_note() {
        widgets::caption(ui, text);
    }
}
