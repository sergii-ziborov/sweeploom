//! Edit mode, the screen side: opening and saving the form, the pane with Save / Cancel pinned under
//! the field list, and the keys.

use eframe::egui::{self, Key, Modifiers, RichText, TextEdit};
use sweeploom_vault::Category;
use zeroize::Zeroizing;

use super::edit::Form;
use super::jobs::Job;
use super::parts::{self, category_name};
use super::state::VaultScreen;
use crate::app::SweepLoomApp;
use crate::theme::Tone;
use crate::widgets;

impl VaultScreen {
    /// Open a blank form. `otp` focuses the one-time code box ("Import otpauth link").
    pub(super) fn start_new(&mut self, category: Category, otp: bool) {
        if category == Category::Passkey {
            self.toasts.info(
                "Passkeys are created by SweepLoom MCP tools.",
                std::time::Instant::now(),
            );
            return;
        }
        self.reveal.clear();
        let mut form = Form::new(category);
        form.focus_totp = otp;
        self.edit = Some(form);
    }

    /// Open the form for the selected item.
    pub(super) fn start_edit(&mut self, ctx: &egui::Context) {
        let Some(item) = self
            .selected_summary()
            .filter(|item| !item.trashed)
            .cloned()
        else {
            return;
        };
        self.reveal.clear();
        let mut form = Form::of(&item);
        if let Some(notes) = self.detail.notes_text() {
            form.notes = Zeroizing::new(notes.to_owned());
            form.notes_pending = false;
        } else {
            self.request_detail(ctx);
        }
        self.edit = Some(form);
    }

    /// Send the form.
    pub(super) fn save_form(&mut self, ctx: &egui::Context) {
        let Some(form) = self.edit.as_mut() else {
            return;
        };
        if form.saving || form.notes_pending {
            return;
        }
        match form.draft() {
            Ok(draft) => {
                form.saving = true;
                form.error = None;
                self.run(
                    ctx,
                    Job::Save {
                        draft: Box::new(draft),
                    },
                );
            }
            Err(text) => form.error = Some(text.to_owned()),
        }
    }
}

/// The edit pane: title, the scrolling field list, and Save / Cancel pinned under it.
pub(super) fn pane(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let ctx = ui.ctx().clone();
    keys(app, &ctx);
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    let title = TextEdit::singleline(&mut form.title)
        .hint_text("Title")
        .font(egui::FontId::proportional(16.0))
        .desired_width(f32::INFINITY);
    if ui.add(title).changed() {
        form.touched = true;
    }
    ui.horizontal(|ui| {
        parts::muted(ui, category_name(form.category));
        ui.add_space(10.0);
        if widgets::check_label(ui, &mut form.favorite, "Favorite").changed() {
            form.touched = true;
        }
    });
    let fixed = 32.0 + 20.0 + 40.0 + 24.0;
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("vault.edit.fixed"), fixed));
    let room = (height - fixed).max(60.0).min(ui.available_height());
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("vault.edit.list"), room));
    super::scroll::list("vault.edit.scroll", room)
        .show(ui, |ui| super::edit_fields::fields(app, ui));
    footer(app, ui);
}

fn footer(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    if let Some(error) = form.error.clone() {
        parts::tone_line(ui, &error, Tone::Warn);
    }
    if let Some(then) = form.discard_prompt.clone() {
        let (mut discard, mut keep) = (false, false);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Discard changes?").strong());
            discard = widgets::danger_button(ui, "Discard", true).clicked();
            keep = widgets::button(ui, "Keep editing", true).clicked();
        });
        if discard {
            app.vault.edit = None;
            if let Some(name) = then {
                app.vault.click_item(&ctx, name);
            }
        } else if keep {
            form.discard_prompt = None;
        }
        return;
    }
    let (ready, saving) = (!form.saving && !form.notes_pending, form.saving);
    let (mut save, mut cancel_it) = (false, false);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if saving { "Saving\u{2026}" } else { "Save" };
            save = widgets::button(ui, label, ready).clicked();
            cancel_it = widgets::button(ui, "Cancel", !saving).clicked();
        });
    });
    if save {
        app.vault.save_form(&ctx);
    }
    if cancel_it {
        cancel(app);
    }
}

/// Cancel: asks first when there are unsaved changes.
pub(super) fn cancel(app: &mut SweepLoomApp) {
    if let Some(form) = app.vault.edit.as_mut() {
        if form.dirty() {
            form.discard_prompt = Some(None);
        } else {
            app.vault.edit = None;
        }
    }
}

/// Ctrl+S saves, Esc closes the generator, then cancels.
fn keys(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let (save, esc) = ctx.input_mut(|input| {
        (
            input.consume_key(Modifiers::COMMAND, Key::S),
            input.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if save {
        app.vault.save_form(ctx);
    }
    if esc {
        if app.vault.generator.is_open() {
            app.vault.generator.close();
        } else {
            cancel(app);
        }
    }
}
