//! Tight tier of the Cleanup output summary.

use eframe::egui::{self, RichText};

use crate::theme;
use crate::widgets::{self, Segment};

/// The breakdown card at the smallest tier: a 56 pt strip with a one-line legend.
pub(super) fn draw(ui: &mut egui::Ui, total: &str, segments: &[Segment]) {
    widgets::card_frame(ui)
        .inner_margin(egui::Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            widgets::row(ui, 20.0, |ui| {
                ui.label(RichText::new("Project output").size(13.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = RichText::new(total).size(13.0).color(theme::muted(ui));
                    ui.add(egui::Label::new(text).truncate());
                });
            });
            widgets::legend_line(ui, segments);
        });
    ui.add_space(theme::SM);
}
