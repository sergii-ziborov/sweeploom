//! Drawing primitives of the tray panel: fitted text, hover and focus fills, hairlines, pills.
//!
//! Every element of the panel has a fixed size, so text is cut with an ellipsis instead of
//! growing the panel. In tests the cuts are counted, which is how the layout test proves that no
//! label is clipped.

use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Rect, Stroke, StrokeKind, pos2};

use crate::theme;
use crate::widgets::Tone;

/// Where tests read the number of cut labels.
#[cfg(test)]
pub(crate) const CLIP_KEY: &str = "sweeploom-tray-panel-clipped";

/// The panel's proportional font at `size` points.
pub(super) fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Width of `text` at `size`.
pub(super) fn width_of(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font(size), Color32::WHITE)
        .size()
        .x
}

/// `text`, cut with an ellipsis so it is at most `max_w` wide.
pub(super) fn fit(ui: &egui::Ui, text: &str, size: f32, max_w: f32) -> String {
    if width_of(ui, text, size) <= max_w {
        return text.to_owned();
    }
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        *data.get_temp_mut_or_default::<u32>(egui::Id::new(CLIP_KEY)) += 1;
    });
    let mut cut: String = text.to_owned();
    while !cut.is_empty() {
        cut.pop();
        let candidate = format!("{}…", cut.trim_end());
        if width_of(ui, &candidate, size) <= max_w {
            return candidate;
        }
    }
    String::new()
}

/// Draw `text` inside `rect`, centred vertically and aligned horizontally.
pub(super) fn text(ui: &egui::Ui, rect: Rect, text: &str, size: f32, color: Color32, align: Align) {
    let shown = fit(ui, text, size, rect.width());
    let galley = ui.painter().layout_no_wrap(shown, font(size), color);
    let x = match align {
        Align::Min => rect.left(),
        Align::Center => rect.center().x - galley.size().x / 2.0,
        Align::Max => rect.right() - galley.size().x,
    };
    let pos = pos2(x, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
}

/// Hover fill, and an accent ring while the keyboard has focus here.
pub(super) fn highlight(ui: &egui::Ui, rect: Rect, hovered: bool, focused: bool) {
    let radius = CornerRadius::same(theme::RADIUS);
    if hovered || focused {
        ui.painter()
            .rect_filled(rect, radius, theme::segment_fill(ui));
    }
    if focused {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.5_f32, theme::accent()),
            StrokeKind::Inside,
        );
    }
}

/// A hairline between two sections, centred in a gap at `y`.
pub(super) fn divider(ui: &egui::Ui, x0: f32, x1: f32, y: f32) {
    ui.painter().hline(x0..=x1, y, theme::card_stroke(ui));
}

/// A rounded status pill with a dot, right-aligned at `right`, centred on `y`.
pub(super) fn pill(ui: &egui::Ui, right: f32, y: f32, label: &str, tone: Tone) {
    let color = theme::tone(ui, tone);
    let w = width_of(ui, label, 11.0) + 24.0;
    let rect = Rect::from_min_max(pos2(right - w, y - 10.0), pos2(right, y + 10.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(10), theme::tone_bg(ui, tone));
    ui.painter()
        .circle_filled(pos2(rect.left() + 10.0, y), 3.0, color);
    let inner = Rect::from_min_max(pos2(rect.left() + 18.0, rect.top()), rect.max);
    text(ui, inner, label, 11.0, color, Align::Min);
}

/// A thin progress bar of `pct` percent inside `rect`.
pub(super) fn progress(ui: &egui::Ui, rect: Rect, pct: u8) {
    let radius = CornerRadius::same(2);
    ui.painter().rect_filled(rect, radius, theme::inset(ui));
    let done = rect.width() * f32::from(pct.min(100)) / 100.0;
    let fill = Rect::from_min_size(rect.min, egui::vec2(done, rect.height()));
    ui.painter().rect_filled(fill, radius, theme::accent());
}
