//! Vault screen. Names and sync results only. Secrets are not drawn.
//!
//! Locked, it is a short form. Unlocked, it is one card with a switch between
//! tokens, logins and pins; the list scrolls and its add form stays pinned.

use std::time::Duration;

use eframe::egui::{self, TextEdit};

use crate::app::SweepLoomApp;
use crate::widgets;

use super::vault_work::token_name;

#[path = "vault_list.rs"]
pub(super) mod list;

/// Encrypted folder, tokens, and fast-forward pins.
pub fn ui_vault(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.vault_view == crate::top_tabs::VaultView::Sync && !crate::edition::STORE {
        crate::drives::ui(app, ui);
        return;
    }
    app.vault.load_saved();
    if app.vault.poll() {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    if app.vault.unlocked {
        list::unlocked(app, ui);
        return;
    }
    widgets::caption(ui, vault_caption());
    folder_row(app, ui);
    passphrase_row(app, ui);
    if !crate::edition::STORE {
        passkey_row(app, ui);
    }
    status(app, ui);
}

fn vault_caption() -> &'static str {
    if crate::edition::STORE {
        "Names are listed. Secrets are not. Copy keeps a token on the clipboard for 30 seconds."
    } else {
        "Names are listed. Secrets and passkey private keys are not. Copy keeps a token on the clipboard for 30 seconds. Bind passkey lets this Mac open the same vault. The system passkey picker is not this screen."
    }
}

fn folder_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label("Folder");
        ui.add(
            TextEdit::singleline(&mut app.vault.folder)
                .desired_width(ui.available_width() - 96.0)
                .hint_text("Vault folder"),
        );
        if widgets::button(ui, "Choose", !app.vault.busy()).clicked() {
            choose(app);
        }
    });
}

fn passphrase_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    ui.horizontal(|ui| {
        ui.label("Passphrase");
        ui.add(
            TextEdit::singleline(&mut app.vault.passphrase)
                .password(true)
                .desired_width(220.0),
        );
        if widgets::button(ui, "Create", !busy).clicked() {
            app.vault.create();
        }
        if widgets::button(ui, "Unlock", !busy).clicked() {
            app.vault.unlock();
        }
        if widgets::button(ui, "Lock", app.vault.unlocked && !busy).clicked() {
            app.vault.lock();
        }
    });
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Working…");
        });
    }
}

fn passkey_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    ui.horizontal(|ui| {
        if widgets::button(ui, "Bind passkey", app.vault.unlocked && !busy).clicked() {
            app.vault.bind_passkey();
        }
        if widgets::button(ui, "Unlock with passkey", !busy).clicked() {
            app.vault.unlock_passkey();
        }
    });
}

/// The last error and note, each on one line.
fn status(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if let Some(error) = &app.vault.error {
        let text = egui::RichText::new(error).color(ui.visuals().error_fg_color);
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(error);
    }
    if !app.vault.note.is_empty() {
        let text = egui::RichText::new(&app.vault.note).color(crate::theme::muted(ui));
        ui.add(egui::Label::new(text.size(12.5)).truncate())
            .on_hover_text(&app.vault.note);
    }
}

/// Token rows: the name, and Copy for a name that can be copied.
pub(super) fn tokens_rows(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32, filter: &str) {
    let rows: Vec<String> = app
        .vault
        .items
        .iter()
        .filter(|row| row.to_lowercase().contains(filter))
        .cloned()
        .collect();
    let busy = app.vault.busy();
    let mut copy = None;
    list::table(
        ui,
        "vault-tokens",
        (height, rows.len()),
        ("No tokens yet.", &[84.0]),
        |mut row| {
            let Some(item) = rows.get(row.index()) else {
                return;
            };
            row.col(|ui| {
                ui.add(egui::Label::new(item).truncate());
            });
            row.col(|ui| {
                if let Some(name) = token_name(item)
                    && widgets::button(ui, "Copy", !busy).clicked()
                {
                    copy = Some(name.to_owned());
                }
            });
        },
    );
    if let Some(name) = copy {
        app.vault.copy_token(&name);
    }
}

/// The add form for tokens: one line.
pub(super) fn tokens_form(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut app.vault.token_name)
                .desired_width(140.0)
                .hint_text("Token name"),
        );
        ui.add(
            TextEdit::singleline(&mut app.vault.token_secret)
                .password(true)
                .desired_width(180.0)
                .hint_text("Secret"),
        );
        if widgets::button(ui, "Store token", !busy).clicked() {
            app.vault.store_token();
        }
    });
}

/// Pin rows.
pub(super) fn pins_rows(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32, filter: &str) {
    let rows: Vec<&String> = app
        .vault
        .pins
        .iter()
        .filter(|row| row.to_lowercase().contains(filter))
        .collect();
    list::table(
        ui,
        "vault-pins",
        (height, rows.len()),
        ("No pins yet.", &[]),
        |mut row| {
            let Some(item) = rows.get(row.index()) else {
                return;
            };
            row.col(|ui| {
                ui.add(egui::Label::new(*item).truncate());
            });
        },
    );
}

/// The add form for pins: two lines and the watch switch.
pub(super) fn pins_form(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut app.vault.pin_name)
                .desired_width(100.0)
                .hint_text("Name"),
        );
        ui.add(
            TextEdit::singleline(&mut app.vault.pin_repo)
                .desired_width(ui.available_width())
                .hint_text("Repo path"),
        );
    });
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut app.vault.pin_paths)
                .desired_width(ui.available_width() - 150.0)
                .hint_text("Relative paths, or ."),
        );
        if widgets::button(ui, "Pin", !busy).clicked() {
            app.vault.pin();
        }
        if widgets::button(ui, "Sync", !busy).clicked() {
            app.vault.sync();
        }
    });
    let mut watch = app.vault.watch;
    ui.horizontal(|ui| {
        if widgets::check(ui, &mut watch).changed() {
            app.vault.set_watch(watch);
        }
        ui.label("Sync when the vault folder appears");
    });
}

fn choose(app: &mut SweepLoomApp) {
    if crate::edition::STORE {
        if let Some(path) = app.grant_folder(None).into_iter().next() {
            app.vault.folder = path.display().to_string();
        }
        return;
    }
    let request = sweeploom_macos::FolderRequest {
        message: "Choose the folder that will hold the encrypted vault.".to_owned(),
        prompt: "Use Folder".to_owned(),
        start: None,
        show_hidden: true,
        multiple: false,
    };
    match sweeploom_macos::pick_folders(&request) {
        Ok(picked) => {
            if let Some(folder) = picked.first() {
                app.vault.folder = folder.path.display().to_string();
            }
        }
        Err(error) => app.vault.error = Some(error.to_string()),
    }
}
