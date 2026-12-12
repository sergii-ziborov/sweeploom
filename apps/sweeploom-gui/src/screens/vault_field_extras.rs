//! The parts of the field list that are not plain rows: the one-time code with its ring, notes, the
//! tags and Quick Fill lines, and the Large type overlay.

use eframe::egui::{self, Pos2, RichText, Sense, Shape, Stroke, vec2};
use sweeploom_vault::{Category, FieldMeta, ItemSummary, totp_code};

use super::fields::{Act, ROW_H, actions_ui, format_code, label_and_value, unix_now};
use super::parts;
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::theme;
use crate::widgets;

pub(super) fn totp_row(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    meta: &FieldMeta,
    acts: &mut Vec<Act>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let Some(spec) = app.vault.detail.totp_spec() else {
        label_and_value(
            ui,
            rect,
            &meta.label,
            "\u{2022}\u{2022}\u{2022} \u{2022}\u{2022}\u{2022}",
            true,
        );
        return;
    };
    let now = unix_now();
    let period = u64::from(spec.period);
    let left = period - now % period;
    let code = totp_code(spec, now);
    label_and_value(ui, rect, &meta.label, &format_code(&code), true);
    let center = egui::pos2(rect.left() + 110.0, rect.top() + 29.0);
    ring(ui, center, left as f32 / period as f32);
    ui.painter().text(
        center + vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        format!("{left} s"),
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    let mut right = actions_ui(ui, rect);
    if parts::icon_button(&mut right, Glyph::Tab(TabGlyph::Copy), "Copy code", true).clicked() {
        acts.push(Act::CopyText(meta.label.clone(), code));
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(500));
}

/// A 14-pt countdown ring: the arc left of the period.
fn ring(ui: &egui::Ui, center: Pos2, fraction: f32) {
    let radius = 7.0;
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(2.0_f32, theme::inset(ui)));
    let steps = 24;
    let sweep = fraction.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let points: Vec<Pos2> = (0..=steps)
        .map(|step| {
            let angle = -std::f32::consts::FRAC_PI_2 + sweep * step as f32 / steps as f32;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    ui.painter()
        .add(Shape::line(points, Stroke::new(2.0_f32, theme::accent())));
}

/// Notes: three lines, with More.
fn notes_row(ui: &mut egui::Ui, text: &str, open: &mut bool) {
    use egui::text::{LayoutJob, TextFormat};
    parts::muted(ui, "Notes");
    let format = TextFormat::simple(egui::FontId::proportional(14.0), ui.visuals().text_color());
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = ui.available_width();
    if !*open {
        job.wrap.max_rows = 3;
    }
    ui.add(egui::Label::new(job));
    let long = text.lines().count() > 3 || text.chars().count() > 150;
    if long
        && ui
            .small_button(if *open { "Less" } else { "More" })
            .clicked()
    {
        *open = !*open;
    }
}

/// Tags, Quick Fill, notes and the passkey note under the fields.
pub(super) fn extras(app: &mut SweepLoomApp, ui: &mut egui::Ui, item: &ItemSummary) {
    let (notes, open) = app.vault.detail.notes_view();
    if let Some(text) = notes.filter(|text| !text.is_empty()) {
        notes_row(ui, text, open);
    }
    if !item.tags.is_empty() {
        row_text(ui, "Tags", &item.tags.join("   "));
    }
    if item.category == Category::Login {
        super::header::quick_fill_row(app, ui, item);
    }
    if item.category == Category::Passkey {
        widgets::caption(ui, "Usable by SweepLoom MCP tools, not by browsers.");
    }
}

fn row_text(ui: &mut egui::Ui, label: &str, value: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    label_and_value(ui, rect, label, value, false);
}

/// The Large type overlay: the secret in 40-pt monospace, every character numbered.
pub(super) fn large_type(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let Some((name, field)) = app.vault.detail.large.clone() else {
        return;
    };
    let Some(value) = app.vault.reveal.get(&name, &field).map(str::to_owned) else {
        // Not loaded yet, or it timed out: the overlay waits one frame, then goes with the value.
        if !app.vault.busy() {
            app.vault.detail.large = None;
        }
        return;
    };
    let modal = egui::Modal::new(egui::Id::new("vault.large")).show(ctx, |ui| {
        ui.set_max_width(560.0);
        ui.label(RichText::new("Large type").strong());
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 10.0);
            for (index, ch) in value.chars().enumerate() {
                ui.vertical(|ui| {
                    ui.label(RichText::new(ch.to_string()).monospace().size(40.0));
                    ui.label(
                        RichText::new((index + 1).to_string())
                            .size(10.0)
                            .color(theme::muted(ui)),
                    );
                });
            }
        });
        ui.add_space(8.0);
        widgets::button(ui, "Close", true).clicked()
    });
    if modal.should_close() || modal.inner {
        app.vault.detail.large = None;
    }
}
