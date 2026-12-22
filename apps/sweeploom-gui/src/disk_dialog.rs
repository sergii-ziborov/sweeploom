//! The confirmation before a cleanup or a move to the Recycle Bin: an
//! `egui::Modal` in the Inspector's look (card surface, header, hairlines).

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, UiBuilder, pos2, vec2,
};

use super::pending::{Dialog, Outcome};
use super::sizes::{Size, size_text, summary, total_text};
use crate::format::short_path;
use crate::icons::{self, Glyph};
use crate::theme::{self, Tone};
use crate::widgets;
use sweeploom_exec::DeleteMode;

const WIDTH: f32 = 640.0;
const HEADER: f32 = 64.0;
const LIST_MAX: f32 = 280.0;
const ROW: f32 = 46.0;

/// Draw the modal and report what the user chose. Esc and a click outside cancel.
pub(super) fn show(ctx: &egui::Context, dialog: &Dialog) -> Outcome {
    let mut outcome = Outcome::Open;
    let modal = egui::Modal::new(egui::Id::new("disk-confirmation"))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                if header(ui, dialog) {
                    outcome = Outcome::Cancel;
                }
                if let Some(mode) = body(ui, dialog) {
                    outcome = Outcome::Mode(mode);
                }
                rule(ui);
                match footer(ui, dialog) {
                    Outcome::Open => {}
                    other => outcome = other,
                }
            });
        });
    if modal.should_close() {
        outcome = Outcome::Cancel;
    }
    outcome
}

fn rule(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, theme::card_stroke(ui).color);
}

/// Icon, title and summary on the left, close on the right. True when closed.
fn header(ui: &mut egui::Ui, dialog: &Dialog) -> bool {
    let (top, _) = ui.allocate_exact_size(vec2(WIDTH, HEADER), Sense::hover());
    let inner = top.shrink2(vec2(20.0, 0.0));
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let closed = crate::inspect::close_button(&mut end).clicked();
    let mid = top.center().y;
    let badge = Rect::from_center_size(pos2(inner.left() + 16.0, mid), vec2(32.0, 32.0));
    let tone = Tone::Warn;
    ui.painter()
        .rect_filled(badge, CornerRadius::same(8), theme::tone_bg(ui, tone));
    icons::paint(
        ui.painter(),
        Glyph::Tab(dialog.glyph),
        badge.shrink(7.0),
        theme::tone(ui, tone),
    );
    let text = Rect::from_min_max(
        pos2(inner.left() + 44.0, mid - 24.0),
        pos2(inner.right() - 36.0, mid + 24.0),
    );
    let mut column = ui.new_child(
        UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
    );
    column.spacing_mut().item_spacing.y = 3.0;
    column.add(
        egui::Label::new(RichText::new(&dialog.title).size(18.0).strong())
            .truncate()
            .selectable(false),
    );
    let slots: Vec<Size> = dialog.rows.iter().map(|(_, size)| *size).collect();
    let muted = theme::muted(&column);
    column.add(
        egui::Label::new(RichText::new(summary(&slots)).size(12.5).color(muted))
            .truncate()
            .selectable(false),
    );
    crate::inspect::hairline(ui, top);
    closed
}

fn body(ui: &mut egui::Ui, dialog: &Dialog) -> Option<DeleteMode> {
    let mut selected = dialog.delete_mode;
    Frame::new()
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(WIDTH - 40.0);
            ui.add(egui::Label::new(RichText::new(&dialog.explainer).size(13.5)).wrap());
            for note in &dialog.notes {
                ui.add_space(theme::SM);
                let color = theme::tone(ui, Tone::Caution);
                ui.add(egui::Label::new(RichText::new(note).size(12.5).color(color)).wrap());
            }
            if crate::edition::STORE {
                ui.add_space(theme::SM);
                let color = theme::tone(ui, Tone::Caution);
                ui.add(
                    egui::Label::new(
                        RichText::new(super::fs::SANDBOX_CAUTION)
                            .size(12.5)
                            .color(color),
                    )
                    .wrap(),
                );
            }
            if let Some(mode) = &mut selected {
                ui.add_space(theme::MD);
                ui.horizontal(|ui| {
                    ui.radio_value(mode, DeleteMode::Standard, "Standard");
                    ui.radio_value(mode, DeleteMode::Fast, "Fast folder deletion");
                });
            }
            ui.add_space(theme::MD);
            list(ui, &dialog.rows);
        });
    selected.filter(|mode| Some(*mode) != dialog.delete_mode)
}

/// The items in an inset well, scrolling inside itself, then the total.
fn list(ui: &mut egui::Ui, rows: &[(PathBuf, Size)]) {
    Frame::new()
        .fill(theme::inset(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(CornerRadius::same(theme::RADIUS_LG))
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.set_width(WIDTH - 40.0 - 24.0 - 2.0);
            // Short windows get a shorter list so the buttons stay on screen.
            let cap = LIST_MAX.min((ui.ctx().content_rect().height() - 360.0).max(ROW * 2.0));
            egui::ScrollArea::vertical()
                .max_height(cap)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // The floating scroll bar must not cover the sizes.
                    let reserve = if rows.len() as f32 * ROW > cap {
                        12.0
                    } else {
                        0.0
                    };
                    for (path, size) in rows {
                        item(ui, path, *size, reserve);
                    }
                });
        });
    ui.add_space(theme::SM);
    let slots: Vec<Size> = rows.iter().map(|(_, size)| *size).collect();
    ui.horizontal(|ui| {
        ui.set_height(20.0);
        ui.label(RichText::new("Total").size(13.0).color(theme::muted(ui)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(total_text(&slots)).size(13.5).strong());
        });
    });
}

/// One row: the name over its folder, the size at the end.
fn item(ui: &mut egui::Ui, path: &Path, size: Size, reserve: f32) {
    let full = short_path(path);
    let (name, parent) = split(&full);
    let muted = theme::muted(ui);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ROW),
        Layout::right_to_left(Align::Center),
        |ui| {
            let size_color = if matches!(size, Size::Known(_)) {
                ui.visuals().text_color()
            } else {
                muted
            };
            ui.add_space(reserve);
            ui.label(RichText::new(size_text(size)).size(13.0).color(size_color));
            ui.add_space(theme::MD);
            let room = vec2(ui.available_width(), ROW);
            ui.allocate_ui_with_layout(room, Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space((ROW - 34.0) / 2.0);
                let first = egui::Label::new(RichText::new(name).size(13.5).strong());
                let second = egui::Label::new(RichText::new(parent).size(12.0).color(muted));
                for label in [first, second] {
                    ui.add(
                        label
                            .truncate()
                            .selectable(false)
                            .show_tooltip_when_elided(false),
                    );
                }
            })
            .response
            .on_hover_text(&full);
        },
    );
}
/// The last path component and the folder holding it. Both separators count.
pub(super) fn split(text: &str) -> (&str, &str) {
    let trimmed = text.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(at) if at + 1 < trimmed.len() => {
            let parent = trimmed[..at].trim_end_matches(['/', '\\']);
            (
                &trimmed[at + 1..],
                if parent.is_empty() {
                    &trimmed[..=at]
                } else {
                    parent
                },
            )
        }
        _ => (trimmed, ""),
    }
}

/// Cancel and the destructive button, right-aligned.
fn footer(ui: &mut egui::Ui, dialog: &Dialog) -> Outcome {
    let mut outcome = Outcome::Open;
    Frame::new()
        .inner_margin(Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            // A fixed row: a centered layout would take all the height the screen offers.
            let size = vec2(WIDTH - 40.0, 30.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                let confirm = if dialog.danger {
                    widgets::danger_button(ui, &dialog.confirm, true)
                } else {
                    widgets::apply_button(ui, &dialog.confirm)
                };
                if confirm.clicked() {
                    outcome = Outcome::Confirm;
                }
                if widgets::button(ui, "Cancel", true).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_visible_when_the_path_is_split() {
        assert_eq!(split(r"C:\Users\me\Ollama"), ("Ollama", r"C:\Users\me"));
        assert_eq!(split("/home/me/models/"), ("models", "/home/me"));
        assert_eq!(split("/models"), ("models", "/"));
        assert_eq!(split("name"), ("name", ""));
    }
}
