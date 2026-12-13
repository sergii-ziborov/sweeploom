//! Colors and small shapes of the timeline bar. `theme.rs` is full, so the
//! rewind tokens live here.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

use super::binning::Marker;
use crate::theme::{self, Tone};

/// CPU line of the spark area.
pub(super) fn cpu_line(ui: &egui::Ui) -> Color32 {
    theme::tone(ui, Tone::Info)
}

/// CPU area under the line.
pub(super) fn cpu_fill(ui: &egui::Ui) -> Color32 {
    cpu_line(ui).gamma_multiply(0.30)
}

/// Network line, normalized to the window's maximum.
pub(super) fn net_line(ui: &egui::Ui) -> Color32 {
    theme::series(ui, 2)
}

/// Covers the part of the track after the scrubber.
pub(super) fn future(ui: &egui::Ui) -> Color32 {
    let alpha = if ui.visuals().dark_mode { 140 } else { 110 };
    let [r, g, b, _] = theme::chrome().to_array();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// Fill of the hidden-in-the-tray band: subtle, not a hatch.
pub(super) fn tray_band(ui: &egui::Ui) -> Color32 {
    theme::muted(ui).gamma_multiply(0.16)
}

/// Color of one marker kind.
pub(super) fn marker_color(ui: &egui::Ui, marker: Marker) -> Color32 {
    match marker {
        Marker::AlertHigh => theme::tone(ui, Tone::Warn),
        Marker::AlertMedium => theme::tone(ui, Tone::Caution),
        Marker::ListenOpen | Marker::AlertLow => theme::tone(ui, Tone::Info),
        Marker::SessionStart => theme::tone(ui, Tone::Ok),
        Marker::Cleared => theme::border_strong(ui),
        Marker::Ended => theme::muted(ui),
    }
}

/// Draw `marker` centered at `at`: diamonds for alerts, a hollow circle for a
/// port that opened, a triangle for a session start, hollow muted shapes for
/// the endings.
pub(super) fn marker(painter: &Painter, at: Pos2, marker: Marker, color: Color32) {
    let diamond = |radius: f32| {
        let points = vec![
            Pos2::new(at.x, at.y - radius),
            Pos2::new(at.x + radius, at.y),
            Pos2::new(at.x, at.y + radius),
            Pos2::new(at.x - radius, at.y),
        ];
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    match marker {
        Marker::AlertHigh | Marker::AlertMedium => {
            painter.add(diamond(3.5));
        }
        Marker::AlertLow => {
            painter.add(diamond(2.5));
        }
        Marker::ListenOpen => {
            painter.circle_stroke(at, 2.5, Stroke::new(1.5_f32, color));
        }
        Marker::Ended => {
            painter.circle_stroke(at, 2.0, Stroke::new(1.0_f32, color));
        }
        Marker::SessionStart => {
            let points = vec![
                Pos2::new(at.x, at.y - 3.0),
                Pos2::new(at.x + 3.0, at.y + 2.5),
                Pos2::new(at.x - 3.0, at.y + 2.5),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Marker::Cleared => {
            let square = Rect::from_center_size(at, egui::vec2(6.0, 6.0));
            painter.rect_stroke(
                square,
                1.0,
                Stroke::new(1.0_f32, color),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// Diagonal hatch inside `rect`: "Not recorded" and spans cut by the memory cap.
pub(super) fn hatch(ui: &egui::Ui, painter: &Painter, rect: Rect) {
    let stroke = Stroke::new(1.0_f32, theme::muted(ui).gamma_multiply(0.45));
    let clipped = painter.with_clip_rect(rect);
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        clipped.line_segment(
            [
                Pos2::new(x, rect.bottom()),
                Pos2::new(x + rect.height(), rect.top()),
            ],
            stroke,
        );
        x += 5.0;
    }
}

/// Dashed vertical line from `top` to `bottom`.
pub(super) fn dashed_vertical(
    painter: &Painter,
    x: f32,
    (top, bottom): (f32, f32),
    stroke: Stroke,
) {
    let mut y = top;
    while y < bottom {
        let end = (y + 3.0).min(bottom);
        painter.line_segment([Pos2::new(x, y), Pos2::new(x, end)], stroke);
        y += 6.0;
    }
}
