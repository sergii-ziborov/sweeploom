//! Logins on the Vault screen. Names, usernames and rules are listed. A
//! password is only typed in, or copied for 30 seconds. Never drawn.

use eframe::egui::{self, RichText, TextEdit};
use sweeploom_vault::LoginView;

use super::vault::list::table;
use crate::app::SweepLoomApp;
use crate::widgets;

/// Width of the Copy, Edit and Delete buttons.
pub(super) const ACTIONS: f32 = 292.0;

/// Stored logins: name, username and rules, with the three actions.
pub(super) fn rows(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32, filter: &str) {
    let busy = app.vault.busy();
    let views: Vec<LoginView> = app
        .vault
        .logins
        .views
        .iter()
        .filter(|view| {
            let text = format!("{} {} {}", view.name, view.username, view.targets.join(" "));
            text.to_lowercase().contains(filter)
        })
        .cloned()
        .collect();
    let mut act = None;
    table(
        ui,
        "vault-logins",
        (height, views.len()),
        ("No logins yet.", &[ACTIONS]),
        |mut row| {
            let Some(view) = views.get(row.index()) else {
                return;
            };
            row.col(|ui| identity(ui, view));
            row.col(|ui| act = act.take().or(actions(app, ui, view, busy)));
        },
    );
    match act {
        Some(Act::Copy(name)) => app.vault.copy_login(&name),
        Some(Act::Edit(view)) => app.vault.edit_login(&view),
        Some(Act::Delete(name)) => {
            app.vault.logins.confirm = None;
            app.vault.remove_item(&name);
        }
        None => {}
    }
}

enum Act {
    Copy(String),
    Edit(LoginView),
    Delete(String),
}

fn identity(ui: &mut egui::Ui, view: &LoginView) {
    let muted = crate::theme::muted(ui);
    ui.spacing_mut().item_spacing.x = 10.0;
    ui.label(RichText::new(&view.name).strong());
    if !view.username.is_empty() {
        ui.label(RichText::new(&view.username).color(muted));
    }
    if !view.targets.is_empty() {
        ui.add(
            egui::Label::new(RichText::new(view.targets.join("  ")).color(muted).small())
                .truncate(),
        );
    }
}

/// Delete needs a second click on the confirming button.
fn actions(app: &mut SweepLoomApp, ui: &mut egui::Ui, view: &LoginView, busy: bool) -> Option<Act> {
    let mut act = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if app.vault.logins.confirm.as_deref() == Some(view.name.as_str()) {
            if widgets::button(ui, "Keep", true).clicked() {
                app.vault.logins.confirm = None;
            }
            if widgets::danger_button(ui, "Confirm delete", !busy).clicked() {
                act = Some(Act::Delete(view.name.clone()));
            }
            return;
        }
        if widgets::button(ui, "Delete", !busy).clicked() {
            app.vault.logins.confirm = Some(view.name.clone());
        }
        if widgets::button(ui, "Edit", !busy).clicked() {
            act = Some(Act::Edit(view.clone()));
        }
        if widgets::button(ui, "Copy password", !busy).clicked() {
            act = Some(Act::Copy(view.name.clone()));
        }
    });
    act
}

/// The add and edit form: three lines.
pub(super) fn form(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    let editing = app.vault.logins.form.editing.clone();
    let form = &mut app.vault.logins.form;
    ui.horizontal(|ui| {
        ui.add_enabled(
            editing.is_none(),
            TextEdit::singleline(&mut form.name)
                .desired_width(140.0)
                .hint_text(match &editing {
                    Some(name) => format!("Edit {name}"),
                    None => "New login: name".to_owned(),
                }),
        );
        ui.add(
            TextEdit::singleline(&mut form.username)
                .desired_width(150.0)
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
                .desired_width(ui.available_width())
                .hint_text(hint),
        );
    });
    ui.add(
        TextEdit::singleline(&mut form.used_in)
            .desired_width(ui.available_width())
            .hint_text("Used in: app:FortiClient.exe site:github.com"),
    );
    let (mut save, mut cancel) = (false, false);
    ui.horizontal(|ui| {
        widgets::check_label(ui, &mut form.press_enter, "Press Enter after the password");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            save = widgets::button(ui, "Save login", !busy).clicked();
            cancel = editing.is_some() && widgets::button(ui, "Cancel", true).clicked();
        });
    });
    if save {
        app.vault.save_login();
    }
    if cancel {
        app.vault.cancel_login_edit();
    }
}
