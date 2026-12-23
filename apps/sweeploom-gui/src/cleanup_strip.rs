//! Tight tier of the Cleanup summary: one strip instead of the breakdown card.

use super::super::*;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets;
use eframe::egui;

/// Tight tier: the breakdown as one 40-pt strip, title and total then as many
/// kind chips as fit, the rest behind a "+N" hover.
pub(super) fn draw(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let state = app.native_cleanup.active();
    let label = app.native_cleanup.pane.label();
    egui::Frame::default()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_LG))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let Some(listing) = &state.listing else {
                    ui.spinner();
                    widgets::caption(
                        ui,
                        format!("Reading {}…", super::reading(app.native_cleanup.pane)),
                    );
                    return;
                };
                let total: u64 = (listing.items.iter())
                    .filter_map(|item| item.bytes)
                    .fold(0, u64::saturating_add);
                ui.label(egui::RichText::new(format!("{label} storage")).strong());
                widgets::caption(
                    ui,
                    format!("{} · {} items", format_bytes(total), listing.items.len()),
                );
                let segments = super::segments(ui, &listing.items);
                let mut shown = 0;
                for segment in &segments {
                    if ui.available_width() < 170.0 {
                        break;
                    }
                    let text = format!("{} \u{b7} {}", segment.label, segment.detail);
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, segment.color);
                    widgets::caption(ui, text);
                    shown += 1;
                }
                if shown < segments.len() {
                    let rest: Vec<_> = (segments[shown..].iter())
                        .map(|segment| format!("{} \u{b7} {}", segment.label, segment.detail))
                        .collect();
                    widgets::caption(ui, format!("+{}", rest.len())).on_hover_text(rest.join("\n"));
                }
            });
        });
    ui.add_space(theme::SM);
}
