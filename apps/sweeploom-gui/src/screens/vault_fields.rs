//! The field list of the detail pane: rows of 44 with a muted label over the value, reveal, copy,
//! open, the one-time code with its countdown ring, and the Large type overlay.
//!
//! A secret is drawn as dots until it is revealed. The summary holds no secret, so a revealed value
//! comes from a worker through `Job::Reveal` and lives in `Revealed` until it times out.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align, Layout, Sense, UiBuilder, vec2};
use sweeploom_vault::{Category, FieldKind, FieldMeta, ItemSummary};

use super::jobs::Job;
use super::parts;
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::screens::vault_clip::ClipHold;
use crate::theme;

/// Row height of a field.
pub(super) const ROW_H: f32 = 44.0;

/// What a row asked for.
pub(super) enum Act {
    Reveal(String),
    Hide(String),
    Copy(String, String),
    CopyText(String, String),
    Open(String),
    Large(String),
}

/// The field that holds the item's main secret, if it has one.
#[must_use]
pub(crate) fn main_secret_id(item: &ItemSummary) -> Option<&str> {
    if item.category == Category::Note {
        return item
            .fields
            .iter()
            .find(|f| f.kind == FieldKind::Note)
            .map(|f| f.id.as_str());
    }
    item.fields
        .iter()
        .find(|field| field.kind == FieldKind::Secret)
        .map(|field| field.id.as_str())
}

/// A field whose value is not drawn until the eye is clicked.
#[must_use]
pub(crate) fn is_hidden(field: &FieldMeta) -> bool {
    field.kind.is_secret() || matches!(field.kind, FieldKind::MonthYear | FieldKind::Note)
}

/// "123 456" for six digits, "1234 5678" for eight.
#[must_use]
pub(crate) fn format_code(code: &str) -> String {
    let split = code.len().div_ceil(2);
    if code.len() < 6 {
        return code.to_owned();
    }
    format!("{} {}", &code[..split], &code[split..])
}

/// Dots for a hidden value: as many as it has characters, between 8 and 12.
#[must_use]
pub(crate) fn dots(len: usize) -> String {
    "\u{2022}".repeat(len.clamp(8, 12))
}

pub(super) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The list. Records its height for the layout tests.
pub(super) fn list(app: &mut SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary, height: f32) {
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new("vault.fields"),
            height.min(ui.available_height()),
        )
    });
    let mut acts = Vec::new();
    super::scroll::list("vault.fields.scroll", height).show(ui, |ui| {
        for meta in &item.fields {
            match meta.kind {
                FieldKind::Totp => super::field_extras::totp_row(app, ui, meta, &mut acts),
                _ => field_row(app, ui, item, meta, &mut acts),
            }
        }
        super::field_extras::extras(app, ui, item);
    });
    for act in acts {
        run(app, ui.ctx(), item, act);
    }
}

pub(super) fn label_and_value(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    label: &str,
    value: &str,
    mono: bool,
) {
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 92.0, rect.bottom()));
    let painter = ui.painter().with_clip_rect(clip);
    painter.text(
        rect.min + vec2(0.0, 5.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    let font = if mono {
        egui::FontId::monospace(14.0)
    } else {
        egui::FontId::proportional(14.0)
    };
    painter.text(
        rect.min + vec2(0.0, 22.0),
        egui::Align2::LEFT_TOP,
        value,
        font,
        ui.visuals().text_color(),
    );
}

pub(super) fn actions_ui(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(egui::Rect::from_min_max(
                egui::pos2(rect.right() - 96.0, rect.top()),
                rect.right_bottom(),
            ))
            .layout(Layout::right_to_left(Align::Center)),
    )
}

fn field_row(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    item: &ItemSummary,
    meta: &FieldMeta,
    acts: &mut Vec<Act>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let hidden = is_hidden(meta);
    let revealed = app
        .vault
        .reveal
        .get(&item.name, &meta.id)
        .map(str::to_owned);
    let plain = item
        .non_secret
        .iter()
        .find(|(id, _)| *id == meta.id)
        .map(|(_, v)| v.clone());
    let shown = match (&revealed, &plain, hidden) {
        (Some(value), _, _) => value.clone(),
        (None, Some(value), false) => value.clone(),
        _ => dots(meta.len),
    };
    label_and_value(ui, rect, &meta.label, &shown, revealed.is_some() || hidden);
    let mut right = actions_ui(ui, rect);
    if hidden {
        if parts::icon_button(&mut right, Glyph::Tab(TabGlyph::Copy), "Copy", true).clicked() {
            acts.push(Act::Copy(meta.id.clone(), meta.label.clone()));
        }
        let (glyph, tip) = if revealed.is_some() {
            (VaultGlyph::EyeOff, "Hide")
        } else {
            (VaultGlyph::Eye, "Reveal")
        };
        if parts::icon_button(&mut right, Glyph::Vault(glyph), tip, true).clicked() {
            acts.push(if revealed.is_some() {
                Act::Hide(meta.id.clone())
            } else {
                Act::Reveal(meta.id.clone())
            });
        }
        let dots = parts::dots_button(&mut right, "More");
        egui::Popup::menu(&dots).show(|ui| {
            if ui.button("Large type").clicked() {
                acts.push(Act::Large(meta.id.clone()));
            }
        });
    } else if let Some(value) = plain {
        if parts::icon_button(&mut right, Glyph::Tab(TabGlyph::Copy), "Copy", true).clicked() {
            acts.push(Act::CopyText(meta.label.clone(), value.clone()));
        }
        let web = value.starts_with("http://") || value.starts_with("https://");
        if meta.kind == FieldKind::Url
            && web
            && parts::icon_button(&mut right, Glyph::Vault(VaultGlyph::Globe), "Open", true)
                .clicked()
        {
            acts.push(Act::Open(value));
        }
    }
}

fn run(app: &mut SweepLoomApp, ctx: &egui::Context, item: &ItemSummary, act: Act) {
    let secs = app.vault.cfg.reveal_s;
    let clip_s = app.vault.cfg.clip_s;
    let name = item.name.clone();
    match act {
        Act::Reveal(field) => app.vault.run(ctx, Job::Reveal { name, field, secs }),
        Act::Hide(field) => app.vault.reveal.hide(&name, &field),
        Act::Copy(field, label) => {
            let label = label.to_lowercase();
            app.vault.record_use(&name);
            app.vault.run(
                ctx,
                Job::Copy {
                    name,
                    field,
                    label,
                    secs: clip_s,
                },
            );
        }
        Act::CopyText(label, value) => app.vault.copy_text(&label.to_lowercase(), &value, clip_s),
        Act::Open(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Act::Large(field) => {
            if app.vault.reveal.get(&name, &field).is_none() {
                app.vault.run(
                    ctx,
                    Job::Reveal {
                        name: name.clone(),
                        field: field.clone(),
                        secs,
                    },
                );
            }
            app.vault.detail.large = Some((name, field));
        }
    }
}

impl super::state::VaultScreen {
    /// Put plain text on the clipboard through `ClipHold` and say so.
    pub(super) fn copy_text(&mut self, label: &str, text: &str, secs: u32) {
        match ClipHold::copy(text, secs) {
            Ok(hold) => {
                if let Some(old) = self.clip.replace(hold) {
                    old.release();
                }
                self.toasts.info(
                    format!("Copied {label}. Clipboard clears in {secs} s."),
                    std::time::Instant::now(),
                );
            }
            Err(text) => self.toasts.info(text, std::time::Instant::now()),
        }
    }

    /// Remember that an item was used (for the "Recently used" sort).
    pub(super) fn record_use(&mut self, name: &str) {
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as i64);
        self.data.usage.insert(name.to_owned(), now);
        if !self.fake {
            super::usage::save(&self.data.usage);
        }
    }
}

#[cfg(test)]
#[path = "vault_fields_tests.rs"]
mod tests;
