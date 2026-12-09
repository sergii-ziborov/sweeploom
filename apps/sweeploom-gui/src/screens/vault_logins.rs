//! Logins on the Vault screen. Names, usernames and rules are listed. A
//! password is only typed in, or copied for 30 seconds. Never drawn.

use eframe::egui::{self, RichText, TextEdit};
use sweeploom_vault::LoginView;

use crate::app::SweepLoomApp;
use crate::widgets;

/// Stored logins for Quick fill, with the add and edit form.
pub(super) fn logins_block(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.label("Logins");
    widgets::caption(
        ui,
        "Quick fill types a login into the window in front. Passwords are never listed.",
    );
    let busy = app.vault.busy();
    let views = app.vault.logins.views.clone();
    if views.is_empty() {
        ui.label("No logins yet.");
    }
    for view in &views {
        row(app, ui, view, busy);
    }
    form(app, ui, busy);
}

fn row(app: &mut SweepLoomApp, ui: &mut egui::Ui, view: &LoginView, busy: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&view.name).strong());
        let muted = crate::theme::muted(ui);
        if !view.username.is_empty() {
            ui.label(RichText::new(&view.username).color(muted));
        }
        if !view.targets.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(view.targets.join("  ")).color(muted).small())
                    .truncate(),
            );
        }
    });
    ui.horizontal(|ui| {
        if widgets::button(ui, "Copy password", !busy).clicked() {
            app.vault.copy_login(&view.name);
        }
        if widgets::button(ui, "Edit", !busy).clicked() {
            app.vault.edit_login(view);
        }
        delete_buttons(app, ui, &view.name, busy);
    });
    ui.add_space(4.0);
}

/// Delete needs a second click on the confirming button.
fn delete_buttons(app: &mut SweepLoomApp, ui: &mut egui::Ui, name: &str, busy: bool) {
    if app.vault.logins.confirm.as_deref() != Some(name) {
        if widgets::button(ui, "Delete", !busy).clicked() {
            app.vault.logins.confirm = Some(name.to_owned());
        }
        return;
    }
    if widgets::danger_button(ui, "Confirm delete", !busy).clicked() {
        app.vault.logins.confirm = None;
        app.vault.remove_item(name);
    }
    if widgets::button(ui, "Keep", true).clicked() {
        app.vault.logins.confirm = None;
    }
}

fn form(app: &mut SweepLoomApp, ui: &mut egui::Ui, busy: bool) {
    let editing = app.vault.logins.form.editing.clone();
    ui.add_space(6.0);
    ui.label(match &editing {
        Some(name) => format!("Edit {name}"),
        None => "New login".to_owned(),
    });
    let form = &mut app.vault.logins.form;
    ui.horizontal(|ui| {
        ui.add_enabled(
            editing.is_none(),
            TextEdit::singleline(&mut form.name)
                .desired_width(140.0)
                .hint_text("Name"),
        );
        ui.add(
            TextEdit::singleline(&mut form.username)
                .desired_width(160.0)
                .hint_text("Username"),
        );
        let hint = if editing.is_some() {
            "New password (empty keeps it)"
        } else {
            "Password"
        };
        ui.add(
            TextEdit::singleline(&mut form.password)
                .password(true)
                .desired_width(190.0)
                .hint_text(hint),
        );
    });
    ui.add(
        TextEdit::singleline(&mut form.used_in)
            .desired_width(ui.available_width())
            .hint_text("Used in: app:FortiClient.exe site:github.com"),
    );
    widgets::check_label(ui, &mut form.press_enter, "Press Enter after the password");
    ui.horizontal(|ui| {
        if widgets::button(ui, "Save login", !busy).clicked() {
            app.vault.save_login();
        }
        if editing.is_some() && widgets::button(ui, "Cancel", true).clicked() {
            app.vault.cancel_login_edit();
        }
    });
}
