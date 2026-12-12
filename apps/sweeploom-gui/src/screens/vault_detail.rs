//! The detail pane of the Items tab: header, field list, health line, meta line and the Quick Fill
//! row. Edit mode replaces the pane (`vault_edit`). Item actions that need no form live here.

use eframe::egui::{self, RichText};
use sweeploom_vault::{ItemSummary, TotpSpec, parse_totp};
use zeroize::Zeroizing;

use super::fields;
use super::jobs::Job;
use super::parts::{self};
use super::state::VaultScreen;
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets;

/// Header 56, rule 9, health 28, meta 20 (A.8).
pub(super) const HEADER_H: f32 = 56.0;
const RULE_H: f32 = 9.0;
const HEALTH_H: f32 = 28.0;
const META_H: f32 = 20.0;

/// What the pane holds for the selected item. Cleared when the selection changes or the vault locks.
#[derive(Default)]
pub(crate) struct Detail {
    totp: Option<TotpSpec>,
    pub(super) seed_requested: bool,
    pub(super) detail_requested: bool,
    pub(super) large: Option<(String, String)>,
    notes: Option<Notes>,
    pub(super) notes_open: bool,
}

struct Notes {
    text: Zeroizing<String>,
    created_ms: i64,
}

impl Detail {
    /// Parse the seed once for the selection.
    pub(crate) fn set_totp(&mut self, seed: &str) {
        self.totp = parse_totp(seed).ok();
    }

    /// The parsed seed, for the code row.
    pub(crate) fn totp_spec(&self) -> Option<&TotpSpec> {
        self.totp.as_ref()
    }

    /// A one-time code is on screen.
    pub(crate) fn has_totp(&self) -> bool {
        self.totp.is_some()
    }

    /// Notes and creation time of the selected item.
    pub(crate) fn set_notes(&mut self, text: Zeroizing<String>, created_ms: i64) {
        self.notes = Some(Notes { text, created_ms });
    }

    /// The notes, once they have arrived and when there are any.
    pub(crate) fn notes_text(&self) -> Option<&str> {
        self.notes.as_ref().map(|notes| notes.text.as_str())
    }

    /// The notes and the More toggle, for drawing.
    pub(crate) fn notes_view(&mut self) -> (Option<&str>, &mut bool) {
        (
            self.notes.as_ref().map(|notes| notes.text.as_str()),
            &mut self.notes_open,
        )
    }
}

impl VaultScreen {
    /// Ask for what the pane needs beyond the summary: the notes and, for a Login with a
    /// one-time code, the seed.
    pub(super) fn request_detail(&mut self, ctx: &egui::Context) {
        let Some(item) = self.selected_summary() else {
            return;
        };
        let (name, totp) = (item.name.clone(), item.has_totp);
        if !self.detail.detail_requested {
            self.detail.detail_requested = true;
            self.run(ctx, Job::Detail { name: name.clone() });
        }
        if totp && !self.detail.seed_requested {
            self.detail.seed_requested = true;
            self.run(ctx, Job::Totp { name });
        }
    }

    /// A click or arrow key on a list row. With unsaved edits it asks first.
    pub(super) fn click_item(&mut self, ctx: &egui::Context, name: String) {
        if let Some(form) = self.edit.as_mut() {
            if form.dirty() {
                form.discard_prompt = Some(Some(name));
                return;
            }
            self.edit = None;
        }
        self.select(Some(name));
        self.request_detail(ctx);
    }

    /// Move the selected item to the trash at once (Undo is offered by the toast).
    pub(super) fn trash_selected(&mut self, ctx: &egui::Context) {
        if let Some(item) = self.selected_summary().filter(|item| !item.trashed) {
            let job = Job::Trash {
                name: item.name.clone(),
                title: item.title.clone(),
            };
            self.run(ctx, job);
        }
    }

    /// Favorite on or off.
    pub(super) fn toggle_favorite(&mut self, ctx: &egui::Context) {
        if let Some(item) = self.selected_summary() {
            let job = Job::Favorite {
                name: item.name.clone(),
                on: !item.favorite,
            };
            self.run(ctx, job);
        }
    }
}

fn health_text(item: &ItemSummary) -> Option<String> {
    let health = item.health;
    if health.reused > 0 {
        let n = health.reused;
        return Some(format!(
            "Reused in {n} other item{}",
            if n == 1 { "" } else { "s" }
        ));
    }
    if health.weak {
        return Some("Weak password".to_owned());
    }
    health.old.then(|| "This password is old".to_owned())
}

/// The detail column: an item, the edit form, or the empty hint.
pub(super) fn pane(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    // A child with its own rect, not a horizontal row: inside a row the child's height is the
    // row's, and the field list would collapse to nothing.
    let rect = ui.available_rect_before_wrap();
    let height = rect.height();
    let inner = egui::Rect::from_min_max(rect.min + egui::vec2(12.0, 0.0), rect.max);
    let layout = egui::Layout::top_down(egui::Align::Min);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    let ui = &mut ui;
    ui.spacing_mut().item_spacing.y = 0.0;
    if app.vault.edit.is_some() {
        super::edit_pane::pane(app, ui, height);
    } else if let Some(item) = app.vault.selected_summary().cloned() {
        item_pane(app, ui, &item, height);
    } else if app.vault.view.matches > 0 || !app.vault.data.ready {
        empty(ui, height, app.vault.data.ready);
    }
}

fn empty(ui: &mut egui::Ui, height: f32, ready: bool) {
    ui.add_space((height / 2.0 - 40.0).max(0.0));
    ui.vertical_centered(|ui| {
        if ready {
            parts::hero(ui, parts::key(), 32.0);
            parts::muted(ui, "Select an item");
        } else {
            parts::muted(ui, "Loading\u{2026}");
        }
    });
}

fn item_pane(app: &mut SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary, height: f32) {
    super::header::header(app, ui, item);
    ui.add_space(RULE_H - 1.0);
    ui.separator();
    let health = health_text(item).filter(|_| !item.trashed);
    let fixed = HEADER_H + RULE_H + META_H + if health.is_some() { HEALTH_H } else { 0.0 };
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new("vault.detail.fixed"), fixed));
    fields::list(app, ui, item, (height - fixed).max(60.0));
    if let Some(text) = health {
        widgets::row(ui, HEALTH_H, |ui| {
            ui.label(
                RichText::new(text)
                    .size(12.5)
                    .color(theme::tone(ui, Tone::Caution)),
            );
            if widgets::button(ui, "Generate new", true).clicked() {
                app.vault.start_edit(ui.ctx());
                if let Some(form) = app.vault.edit.as_mut() {
                    form.want_gen = item
                        .fields
                        .iter()
                        .find(|f| f.kind.is_secret() && f.id != "totp")
                        .map(|f| f.id.clone());
                }
            }
        });
    }
    meta(app, ui, item);
}

fn meta(app: &SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64);
    let mut text = format!("Modified {}", parts::ago(now, item.modified_ms));
    if let Some(created) = app
        .vault
        .detail
        .notes
        .as_ref()
        .map(|n| n.created_ms)
        .filter(|ms| *ms > 0)
    {
        text.push_str(&format!(" \u{00b7} Created {}", parts::date_text(created)));
    }
    widgets::row(ui, META_H, |ui| {
        parts::muted(ui, &text);
    });
}

#[cfg(test)]
#[path = "vault_detail_tests.rs"]
mod tests;
