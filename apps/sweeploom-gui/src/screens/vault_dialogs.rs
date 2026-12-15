//! The Vault's small modals: change passphrase, delete forever, and "create a new vault here".
//! Drawn from the Items tab and from Settings › Vault, so both entry points show the same dialog.

use eframe::egui::{self, RichText, TextEdit};
use zeroize::Zeroizing;

use super::jobs::Job;
use super::state::{Dialog, VaultScreen};
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets;

/// What was typed into the change-passphrase dialog.
pub(crate) struct PassForm {
    pub(super) current: Zeroizing<String>,
    pub(super) new: Zeroizing<String>,
    pub(super) repeat: Zeroizing<String>,
    /// Also replace the encryption key (A.5). On by default.
    pub(super) rotate: bool,
    pub(super) show: bool,
    /// Opened from the one-time card about older drive copies: say what rotating does.
    pub(super) from_offer: bool,
}

impl Default for PassForm {
    fn default() -> Self {
        Self {
            current: Zeroizing::default(),
            new: Zeroizing::default(),
            repeat: Zeroizing::default(),
            rotate: true,
            show: false,
            from_offer: false,
        }
    }
}

impl PassForm {
    /// The dialog can be submitted.
    pub(crate) fn ready(&self) -> bool {
        !self.current.is_empty() && !self.new.is_empty() && *self.new == *self.repeat
    }
}

/// Draw whichever dialog is open.
pub(in crate::screens) fn draw(app: &mut SweepLoomApp, ctx: &egui::Context) {
    match app.vault.dialog {
        Some(Dialog::Passphrase) => passphrase(app, ctx),
        Some(Dialog::Purge) => purge(app, ctx),
        Some(Dialog::CreateAnyway) => create_anyway(app, ctx),
        None => {}
    }
}

fn close(screen: &mut VaultScreen) {
    screen.dialog = None;
    screen.pass_form = PassForm::default();
    screen.error = None;
}

fn passphrase(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let busy = app.vault.busy();
    let mut submit = false;
    let modal = egui::Modal::new(egui::Id::new("vault.passphrase")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label(RichText::new("Change passphrase").size(16.0).strong());
        ui.add_space(6.0);
        if app.vault.pass_form.from_offer {
            widgets::caption(ui, super::rotate::OFFER);
            widgets::caption(ui, super::rotate::DIALOG_NOTE);
            ui.add_space(6.0);
        }
        let form = &mut app.vault.pass_form;
        for (hint, text) in [
            ("Current passphrase", &mut form.current),
            ("New passphrase", &mut form.new),
            ("Repeat the new passphrase", &mut form.repeat),
        ] {
            ui.add(
                TextEdit::singleline(&mut **text)
                    .password(!form.show)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
        }
        widgets::check_label(ui, &mut form.show, "Show what I type");
        strength(ui, &form.new);
        widgets::check_label(
            ui,
            &mut form.rotate,
            "Also replace the encryption key (recommended if the passphrase may have leaked)",
        );
        let note = if form.rotate {
            "Old copies of the vault still open with the old passphrase and old key; delete them if they may have leaked."
        } else {
            "Copies of the vault file made earlier still open with the old passphrase."
        };
        widgets::caption(ui, note);
        if let Some(error) = app.vault.error.clone() {
            ui.colored_label(theme::tone(ui, Tone::Warn), error);
        }
        let ready = app.vault.pass_form.ready() && !busy;
        ui.horizontal(|ui| {
            submit = widgets::primary_button(ui, "Change passphrase").clicked() && ready;
            if widgets::button(ui, "Cancel", !busy).clicked() {
                close(&mut app.vault);
            }
        });
    });
    if modal.should_close() && !busy {
        close(&mut app.vault);
    } else if submit {
        let new = Zeroizing::new(app.vault.pass_form.new.to_string());
        let current = Zeroizing::new(app.vault.pass_form.current.to_string());
        let rotate = app.vault.pass_form.rotate;
        app.vault.run(
            ctx,
            Job::ChangePass {
                current,
                new,
                rotate,
            },
        );
    }
}

fn strength(ui: &mut egui::Ui, pass: &str) {
    if pass.is_empty() {
        return;
    }
    let score = sweeploom_vault::strength(pass);
    let tone = match score.score {
        0 | 1 => Tone::Warn,
        2 => Tone::Caution,
        _ => Tone::Ok,
    };
    ui.horizontal(|ui| {
        widgets::meter(
            ui,
            f32::from(score.score + 1) / 5.0,
            theme::tone(ui, tone),
            140.0,
            6.0,
        );
        super::parts::muted(
            ui,
            &format!("{} \u{00b7} {:.0} bits", score.label, score.bits),
        );
    });
}

fn purge(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let Some(item) = app.vault.selected_summary().cloned() else {
        app.vault.dialog = None;
        return;
    };
    let mut gone = false;
    let modal = egui::Modal::new(egui::Id::new("vault.purge")).show(ctx, |ui| {
        ui.label(RichText::new("Delete forever?").size(16.0).strong());
        widgets::caption(
            ui,
            format!(
                "{} will be deleted. This cannot be undone.",
                super::parts::plain(&item.title, 60)
            ),
        );
        ui.horizontal(|ui| {
            gone = widgets::danger_button(ui, "Delete forever", true).clicked();
            if widgets::button(ui, "Cancel", true).clicked() {
                app.vault.dialog = None;
            }
        });
    });
    if gone {
        app.vault.dialog = None;
        app.vault.select(None);
        app.vault.run(ctx, Job::Purge { name: item.name });
    } else if modal.should_close() {
        app.vault.dialog = None;
    }
}

fn create_anyway(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let mut create = false;
    let modal = egui::Modal::new(egui::Id::new("vault.create.anyway")).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.label(
            RichText::new("Create a new vault here?")
                .size(16.0)
                .strong(),
        );
        widgets::caption(ui, VaultScreen::create_anyway_text());
        ui.horizontal(|ui| {
            create = widgets::danger_button(ui, "Create a new vault", true).clicked();
            if widgets::button(ui, "Cancel", true).clicked() {
                app.vault.dialog = None;
            }
        });
    });
    if create {
        app.vault.create_here();
    } else if modal.should_close() {
        app.vault.dialog = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_wants_all_three_boxes_and_two_equal_new_passphrases() {
        let mut form = PassForm::default();
        assert!(form.rotate && !form.ready());
        form.current = Zeroizing::new("old".into());
        form.new = Zeroizing::new("new-one".into());
        assert!(!form.ready());
        form.repeat = Zeroizing::new("new-one".into());
        assert!(form.ready());
        form.repeat = Zeroizing::new("different".into());
        assert!(!form.ready());
    }
}
