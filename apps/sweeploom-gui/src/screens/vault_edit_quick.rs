//! The tags, notes and Quick Fill parts of the edit form.

use eframe::egui::{self, RichText, TextEdit};
use sweeploom_vault::Category;

use super::edit::Form;
use super::logins::{self, Recipe};
use super::parts;
use crate::app::SweepLoomApp;
use crate::theme::Tone;
use crate::widgets;

pub(super) fn tags(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Tags").size(12.0));
        ui.add_space(6.0);
        let mut gone = None;
        for (index, tag) in form.tags.iter().enumerate() {
            if ui.small_button(format!("{tag} \u{00d7}")).clicked() {
                gone = Some(index);
            }
        }
        if let Some(index) = gone {
            form.tags.remove(index);
            form.touched = true;
        }
        let edit = ui.add(
            TextEdit::singleline(&mut form.tag_input)
                .hint_text("Add tag")
                .desired_width(80.0),
        );
        let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let tag = form.tag_input.trim().to_owned();
        let fresh = !form.tags.iter().any(|have| have.eq_ignore_ascii_case(&tag));
        if enter && !tag.is_empty() && tag.chars().count() <= 32 && form.tags.len() < 16 && fresh {
            form.tags.push(tag);
            form.tag_input.clear();
            form.touched = true;
        }
    });
}

pub(super) fn notes(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    if form.category == Category::Note {
        return;
    }
    parts::muted(ui, "Notes");
    let pending = form.notes_pending;
    let edit = TextEdit::multiline(&mut *form.notes)
        .hint_text(if pending { "Loading\u{2026}" } else { "" })
        .desired_rows(3)
        .desired_width(f32::INFINITY);
    if ui.add_enabled(!pending, edit).changed() {
        form.touched = true;
    }
}

pub(super) fn quick_fill(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let hotkey = app.prefs.quick_fill_hotkey.clone();
    let last = crate::quick_fill::last_rule(std::time::Duration::from_secs(600));
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    ui.add_space(4.0);
    parts::muted(ui, "QUICK FILL");
    ui.horizontal_wrapped(|ui| {
        let mut gone = None;
        for (index, rule) in form.targets.iter().enumerate() {
            let chip = ui.small_button(format!("{rule} \u{00d7}"));
            if chip.on_hover_text(logins::explain(rule)).clicked() {
                gone = Some(index);
            }
        }
        if let Some(index) = gone {
            form.targets.remove(index);
            form.touched = true;
        }
    });
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 110.0).max(80.0);
        ui.add(
            TextEdit::singleline(&mut form.target_input)
                .hint_text("app:Program.exe  site:example.com  title:Sign in")
                .desired_width(width),
        );
        if widgets::button(ui, "+ Add target", true).clicked() {
            match logins::clean_rule(&form.target_input, &form.targets) {
                Ok(rule) => {
                    form.targets.push(rule);
                    form.target_input.clear();
                    form.target_error = None;
                    form.touched = true;
                }
                Err(text) => form.target_error = Some(text),
            }
        }
    });
    if let Some(text) = form.target_error {
        parts::tone_line(ui, text, Tone::Warn);
    }
    if let Some(rule) = last
        && !form.targets.contains(&rule)
        && widgets::button(ui, &format!("Use last window: {rule}"), true).clicked()
    {
        form.targets.push(rule);
        form.touched = true;
    }
    recipe(ui, form);
    parts::muted(ui, &format!("Press {hotkey} in the sign-in window."));
}

fn recipe(ui: &mut egui::Ui, form: &mut Form) {
    if let Some(custom) = form.custom_recipe.clone() {
        ui.horizontal(|ui| {
            parts::muted(ui, &format!("Custom recipe: {custom}"));
            if widgets::button(ui, "Reset", true).clicked() {
                form.custom_recipe = None;
                form.recipe = Recipe::default();
                form.touched = true;
            }
        });
        return;
    }
    let before = form.recipe;
    widgets::check_label(ui, &mut form.recipe.username, "Type username");
    ui.add_enabled_ui(form.recipe.username, |ui| {
        widgets::check_label(ui, &mut form.recipe.tab, "Press Tab");
    });
    widgets::check_label(ui, &mut form.recipe.enter, "Press Enter after the password");
    if !form.recipe.username {
        form.recipe.tab = false;
    }
    if form.recipe != before {
        form.touched = true;
    }
}
