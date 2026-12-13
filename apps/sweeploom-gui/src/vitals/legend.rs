//! The key of a chart with more than one series: a swatch drawn in the series' own style and its
//! name, in the chart's title row.

use eframe::egui::{self, Color32, RichText, Sense, Stroke, vec2};

use crate::theme;
use crate::widgets::series::Style;

/// One swatch and name per series, left to right.
pub(super) fn draw<'a>(ui: &mut egui::Ui, items: impl Iterator<Item = (&'a str, Color32, Style)>) {
    for (label, color, style) in items {
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 10.0), Sense::hover());
        let painter = ui.painter();
        match style {
            Style::Area => {
                painter.rect_filled(
                    rect.shrink2(vec2(0.0, 1.0)),
                    2.0,
                    color.gamma_multiply(0.55),
                );
                painter.hline(
                    rect.x_range(),
                    rect.top() + 1.0,
                    Stroke::new(1.5_f32, color),
                );
            }
            Style::Dashed => {
                for x in [rect.left(), rect.center().x + 1.0] {
                    painter.hline(x..=x + 5.0, rect.center().y, Stroke::new(1.5_f32, color));
                }
            }
            Style::Line | Style::MaxLine => {
                painter.hline(rect.x_range(), rect.center().y, Stroke::new(1.5_f32, color));
            }
        }
        ui.label(RichText::new(label).size(11.5).color(theme::muted(ui)));
    }
}
