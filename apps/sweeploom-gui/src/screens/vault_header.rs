//! The detail pane's header, the Quick Fill row and the keyboard shortcuts of the Items tab.

use eframe::egui::{self, Align, Key, Layout, Modifiers, Sense, UiBuilder, vec2};
use sweeploom_vault::ItemSummary;

use super::detail::HEADER_H;
use super::fields;
use super::jobs::Job;
use super::logins::{self, Recipe};
use super::parts::{self, category_name};
use super::state::Dialog;
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, VaultGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

pub(super) fn header(app: &mut SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_H), Sense::hover());
    let tile = egui::Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(40.0, 40.0));
    parts::monogram(ui, tile, &item.title, item.category);
    let x = tile.right() + 10.0;
    let clip = egui::Rect::from_min_max(
        egui::pos2(x, rect.top()),
        egui::pos2(rect.right() - 150.0, rect.bottom()),
    );
    let painter = ui.painter().with_clip_rect(clip);
    painter.text(
        egui::pos2(x, rect.top() + 9.0),
        egui::Align2::LEFT_TOP,
        &item.title,
        egui::FontId::proportional(18.0),
        ui.visuals().strong_text_color(),
    );
    let sub = if item.subtitle.is_empty() {
        category_name(item.category).to_owned()
    } else {
        format!(
            "{} \u{00b7} {}",
            category_name(item.category),
            item.subtitle
        )
    };
    painter.text(
        egui::pos2(x, rect.top() + 33.0),
        egui::Align2::LEFT_TOP,
        sub,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(egui::Rect::from_min_max(
                egui::pos2(rect.right() - 160.0, rect.top()),
                rect.right_bottom(),
            ))
            .layout(Layout::right_to_left(Align::Center)),
    );
    let ctx = ui.ctx().clone();
    let dots = parts::dots_button(&mut right, "More");
    egui::Popup::menu(&dots).show(|ui| {
        if item.trashed {
            if ui.button("Restore").clicked() {
                app.vault.run(
                    &ctx,
                    Job::Restore {
                        name: item.name.clone(),
                    },
                );
            }
            if ui.button("Delete forever\u{2026}").clicked() {
                app.vault.dialog = Some(Dialog::Purge);
            }
        } else if ui.button("Move to Trash").clicked() {
            app.vault.trash_selected(&ctx);
        }
    });
    if item.trashed {
        if widgets::button(&mut right, "Restore", true).clicked() {
            app.vault.run(
                &ctx,
                Job::Restore {
                    name: item.name.clone(),
                },
            );
        }
        return;
    }
    if widgets::button(&mut right, "Edit", true).clicked() {
        app.vault.start_edit(&ctx);
    }
    let star = if item.favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let ink = if item.favorite {
        theme::tone(&right, Tone::Caution)
    } else {
        theme::muted(&right)
    };
    let (rect, response) = right.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    crate::icons::paint(
        right.painter(),
        Glyph::Vault(VaultGlyph::Star),
        rect.shrink(4.0),
        ink,
    );
    if widgets::pointer(response.on_hover_text(star)).clicked() {
        app.vault.toggle_favorite(&ctx);
    }
}

/// The Quick Fill row of a Login: the rules as chips, the recipe, and Edit.
pub(super) fn quick_fill_row(app: &mut SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), fields::ROW_H + 8.0),
        Sense::hover(),
    );
    ui.painter().text(
        rect.min + vec2(0.0, 5.0),
        egui::Align2::LEFT_TOP,
        "Quick Fill",
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    let mut line = ui.new_child(
        UiBuilder::new()
            .max_rect(egui::Rect::from_min_max(
                rect.min + vec2(0.0, 22.0),
                egui::pos2(rect.right() - 56.0, rect.bottom()),
            ))
            .layout(Layout::left_to_right(Align::Min)),
    );
    line.spacing_mut().item_spacing.x = 4.0;
    if item.targets.is_empty() {
        parts::muted(&mut line, "No rules yet");
    }
    for rule in item.targets.iter().take(4) {
        let (fill, ink) = (theme::inset(&line), theme::muted(&line));
        widgets::chip(&mut line, rule, fill, ink).on_hover_text(logins::explain(rule));
    }
    if let Some(recipe) =
        Recipe::parse(item.sequence.as_deref()).filter(|r| *r != Recipe::default())
    {
        let (fill, ink) = (theme::inset(&line), theme::muted(&line));
        widgets::chip(&mut line, &recipe.summary(), fill, ink);
    }
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(egui::Rect::from_min_max(
                egui::pos2(rect.right() - 54.0, rect.top() + 18.0),
                rect.right_bottom(),
            ))
            .layout(Layout::right_to_left(Align::Min)),
    );
    if widgets::button(&mut right, "Edit", true).clicked() {
        app.vault.start_edit(ui.ctx());
    }
}

/// Ctrl+C, Ctrl+Shift+C, Ctrl+N, Del and Ctrl+L, when no text field has the keys.
pub(super) fn shortcuts(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let (copy, user, new, del, lock) = ctx.input_mut(|input| {
        let copy_event = input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Copy));
        (
            copy_event || input.consume_key(Modifiers::COMMAND, Key::C),
            input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C),
            input.consume_key(Modifiers::COMMAND, Key::N),
            input.consume_key(Modifiers::NONE, Key::Delete),
            input.consume_key(Modifiers::COMMAND, Key::L),
        )
    });
    if lock {
        app.vault.lock_now(super::state::LockReason::User);
        return;
    }
    if new {
        app.vault.start_new(sweeploom_vault::Category::Login, false);
        return;
    }
    let Some(item) = app.vault.selected_summary().cloned() else {
        return;
    };
    if del {
        app.vault.trash_selected(ctx);
    }
    let secs = app.vault.cfg.clip_s;
    if copy && let Some(field) = fields::main_secret_id(&item) {
        let label = item
            .fields
            .iter()
            .find(|f| f.id == field)
            .map_or_else(|| "secret".to_owned(), |f| f.label.to_lowercase());
        app.vault.record_use(&item.name);
        app.vault.run(
            ctx,
            Job::Copy {
                name: item.name.clone(),
                field: field.to_owned(),
                label,
                secs,
            },
        );
    }
    if user && let Some((_, value)) = item.non_secret.iter().find(|(id, _)| id == "username") {
        app.vault.copy_text("username", value, secs);
    }
}
