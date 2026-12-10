//! Clickable list rows whose title truncates around fixed metrics.

use eframe::egui::{self, CornerRadius, Margin, RichText, Sense};

use super::{hover_stroke, pointer};
use crate::theme;

/// Clickable listing row. Returns the row response.
#[allow(dead_code)]
pub fn list_row_at(ui: &mut egui::Ui, title: &str, meta: &str, detail: &str) -> egui::Response {
    let id = ui.id().with(title);
    let inner = egui::Frame::default()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            // Right to left: meta keeps its width, detail gets at most 45% of
            // the rest, and the title truncates into whatever remains.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // A fixed row height first, so every item centres on the same line.
                ui.set_min_height(ui.spacing().interact_size.y);
                if !meta.is_empty() {
                    ui.add(egui::Label::new(RichText::new(meta).strong()).selectable(false));
                    ui.add_space(theme::SM);
                }
                if !detail.is_empty() {
                    let text = RichText::new(detail).size(12.5).color(theme::muted(ui));
                    let width = text_width(ui, &text).min(ui.available_width() * 0.45);
                    let height = ui.spacing().interact_size.y;
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, height),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(text).selectable(false).truncate());
                        },
                    );
                    ui.add_space(theme::SM);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(title).strong())
                            .selectable(false)
                            .truncate(),
                    )
                    .on_hover_text(title);
                });
            });
        });
    let response = pointer(inner.response.interact(Sense::click()));
    hover_stroke(ui, id, response.rect, response.hovered(), 8.0);
    ui.add_space(6.0);
    response
}

/// Accent-colored text on the `inset` fill: a 24 px pill that reads as a link
/// (the Inspector's "Part of session" chip, "Open ›" rows, "N alerts").
pub fn link_chip(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let color = if ui.visuals().dark_mode {
        theme::accent_soft()
    } else {
        egui::Color32::from_rgb(133, 86, 15)
    };
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), color);
    let size = egui::vec2(galley.size().x + 20.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter().rect_filled(rect, 12.0, theme::inset(ui));
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            12.0,
            egui::Stroke::new(1.0_f32, theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    let at = egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    pointer(response)
}

/// A left-to-right row of exactly `height` whose items sit on its centre line.
/// Unlike `ui.horizontal` it is not stretched to the 28 px control height.
pub fn row<R>(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let size = egui::vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(size);
            add(ui)
        },
    )
    .inner
}

/// A small circled question mark; hovering shows `text`. Takes the place of a
/// caption or hint line on pages that must not grow.
pub fn info_mark(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
    let ink = if response.hovered() {
        ui.visuals().text_color()
    } else {
        theme::muted(ui)
    };
    ui.painter().circle_stroke(
        rect.center(),
        7.5,
        egui::Stroke::new(1.0_f32, ink.gamma_multiply(0.8)),
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        egui::FontId::proportional(11.0),
        ink,
    );
    response.on_hover_ui(|ui| {
        ui.set_max_width(340.0);
        ui.label(text);
    })
}

/// Unwrapped width of `text` in this ui's style.
fn text_width(ui: &egui::Ui, text: &RichText) -> f32 {
    egui::WidgetText::from(text.clone())
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x
}
