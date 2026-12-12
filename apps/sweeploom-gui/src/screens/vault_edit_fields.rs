//! The scrolling part of the edit form: field inputs, + Add field, tags, notes and Quick Fill.
//! Labels sit above inputs, so every input gets the full row (A.8, edit mode at 368 wide).

use eframe::egui::{self, TextEdit};
use sweeploom_vault::{Category, FieldKind};

use super::edit::{FormField, blank};
use super::edit_quick;
use super::jobs::Job;
use super::parts;
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::widgets;

/// What a field row asked for; applied after the loop so the form is not borrowed twice.
enum Ask {
    Eye(usize),
    Change(usize),
    Dice(usize, egui::Rect),
    Remove(usize),
}

/// Everything under the title: fields, tags, notes and, for a Login, Quick Fill.
pub(super) fn fields(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let count = app.vault.edit.as_ref().map_or(0, |form| form.fields.len());
    let mut asks = Vec::new();
    for index in 0..count {
        field_input(app, ui, index, &mut asks);
    }
    add_field(app, ui);
    edit_quick::tags(app, ui);
    edit_quick::notes(app, ui);
    if app
        .vault
        .edit
        .as_ref()
        .is_some_and(|form| form.category == Category::Login)
    {
        edit_quick::quick_fill(app, ui);
    }
    for ask in asks {
        apply(app, ui.ctx(), ask);
    }
}

fn field_input(app: &mut SweepLoomApp, ui: &mut egui::Ui, index: usize, asks: &mut Vec<Ask>) {
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    let focus_totp = std::mem::take(&mut form.focus_totp);
    let Some(field) = form.fields.get_mut(index) else {
        return;
    };
    parts::muted(ui, &field.label);
    let secret = field.kind.is_secret() || (field.stored && !field.loaded);
    let stored = field.stored && !field.loaded;
    let note = field.kind == FieldKind::Note && !stored;
    let mut changed = false;
    // The buttons sit at the right edge and the input takes what is left, so a row never overflows.
    widgets::row(ui, if note { 70.0 } else { 30.0 }, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if field.custom
                && parts::icon_button(ui, Glyph::Tab(TabGlyph::Close), "Remove field", true)
                    .clicked()
            {
                asks.push(Ask::Remove(index));
            }
            if stored && widgets::button(ui, "Change", true).clicked() {
                asks.push(Ask::Change(index));
            }
            let dice = secret && !stored && field.kind == FieldKind::Secret;
            let dice = dice
                && parts::icon_button(ui, Glyph::Vault(VaultGlyph::Dice), "Generate", true)
                    .clicked();
            if secret {
                eye_button(ui, field.eye, index, asks);
            }
            let width = (ui.available_width() - 4.0).max(80.0);
            if stored {
                let text = &mut "\u{2022}".repeat(10);
                ui.add_enabled(false, TextEdit::singleline(text).desired_width(width));
            } else if note {
                let edit = TextEdit::multiline(&mut *field.value)
                    .desired_rows(3)
                    .desired_width(width);
                changed |= ui.add(edit).changed();
            } else {
                let hint = match field.kind {
                    FieldKind::Date => "YYYY-MM-DD",
                    FieldKind::MonthYear => "MM/YY",
                    FieldKind::Totp => "otpauth:// link or secret key",
                    _ => "",
                };
                let edit = ui.add(
                    TextEdit::singleline(&mut *field.value)
                        .password(secret && !field.eye)
                        .hint_text(hint)
                        .desired_width(width),
                );
                if focus_totp && field.kind == FieldKind::Totp {
                    edit.request_focus();
                }
                changed |= edit.changed();
                let asked = form.want_gen.as_deref() == Some(field.id.as_str());
                if asked {
                    form.want_gen = None;
                }
                if asked || dice {
                    asks.push(Ask::Dice(index, edit.rect));
                }
            }
        });
    });
    if changed {
        field.changed = true;
        form.touched = true;
    }
}

fn eye_button(ui: &mut egui::Ui, eye: bool, index: usize, asks: &mut Vec<Ask>) {
    let (glyph, tip) = if eye {
        (VaultGlyph::EyeOff, "Hide")
    } else {
        (VaultGlyph::Eye, "Show")
    };
    if parts::icon_button(ui, Glyph::Vault(glyph), tip, true).clicked() {
        asks.push(Ask::Eye(index));
    }
}
fn apply(app: &mut SweepLoomApp, ctx: &egui::Context, ask: Ask) {
    let prefs = app.prefs.vault.clone();
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    match ask {
        Ask::Eye(index) => {
            let name = form.name.clone();
            if let Some(field) = form.fields.get_mut(index) {
                field.eye = !field.eye;
                if field.eye && field.stored && !field.loaded {
                    field.eye = false;
                    if let Some(name) = name {
                        let job = Job::FormSecret {
                            name,
                            field: field.id.clone(),
                        };
                        app.vault.run(ctx, job);
                    }
                }
            }
        }
        Ask::Change(index) => {
            if let Some(field) = form.fields.get_mut(index) {
                field.loaded = true;
                field.changed = true;
                field.eye = true;
                field.value.clear();
                form.touched = true;
            }
        }
        Ask::Dice(index, at) => {
            if let Some(field) = form.fields.get(index) {
                let id = field.id.clone();
                app.vault.generator.open_for(&id, at, &prefs);
            }
        }
        Ask::Remove(index) => {
            if index < form.fields.len() {
                form.fields.remove(index);
                form.touched = true;
            }
        }
    }
}

fn add_field(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(form) = app.vault.edit.as_mut() else {
        return;
    };
    ui.menu_button("+ Add field", |ui| {
        let kinds = [
            (FieldKind::Text, "Text"),
            (FieldKind::Secret, "Secret"),
            (FieldKind::Url, "URL"),
            (FieldKind::Email, "Email"),
            (FieldKind::Phone, "Phone"),
            (FieldKind::Date, "Date"),
            (FieldKind::Totp, "One-time code"),
        ];
        for (kind, label) in kinds {
            if ui.button(label).clicked() && form.fields.len() < 64 {
                let mut field: FormField = blank(&parts::random_hex8(), label, kind);
                field.custom = true;
                form.fields.push(field);
                form.touched = true;
                ui.close();
            }
        }
    });
}
