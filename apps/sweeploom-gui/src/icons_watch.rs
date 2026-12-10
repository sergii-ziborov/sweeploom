//! Watch tab glyphs: shield, alert triangle and rules checklist. First cut.

use eframe::egui::{self, Color32, Rect, Shape, Stroke, StrokeKind};

use super::at;

fn closed(painter: &egui::Painter, rect: Rect, points: &[(f32, f32)], stroke: Stroke) {
    let mut line: Vec<_> = points.iter().map(|&(x, y)| at(rect, x, y)).collect();
    if let Some(first) = line.first().copied() {
        line.push(first);
    }
    painter.add(Shape::line(line, stroke));
}

pub(super) fn shield(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    closed(
        painter,
        rect,
        &[
            (0.5, 0.05),
            (0.92, 0.2),
            (0.92, 0.5),
            (0.5, 0.96),
            (0.08, 0.5),
            (0.08, 0.2),
        ],
        stroke,
    );
    painter.add(Shape::line(
        vec![
            at(rect, 0.32, 0.48),
            at(rect, 0.46, 0.62),
            at(rect, 0.7, 0.34),
        ],
        stroke,
    ));
}

pub(super) fn alert(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    closed(
        painter,
        rect,
        &[(0.5, 0.08), (0.96, 0.9), (0.04, 0.9)],
        stroke,
    );
    painter.line_segment([at(rect, 0.5, 0.38), at(rect, 0.5, 0.62)], stroke);
    painter.circle_filled(at(rect, 0.5, 0.76), (rect.width() * 0.06).max(1.0), color);
}

/// Bin: handle, lid line, tapered body and two slats.
pub(super) fn trash(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    painter.line_segment([at(rect, 0.38, 0.12), at(rect, 0.62, 0.12)], stroke);
    painter.line_segment([at(rect, 0.1, 0.24), at(rect, 0.9, 0.24)], stroke);
    closed(
        painter,
        rect,
        &[(0.2, 0.24), (0.27, 0.92), (0.73, 0.92), (0.8, 0.24)],
        stroke,
    );
    for x in [0.4, 0.6] {
        painter.line_segment([at(rect, x, 0.4), at(rect, x, 0.76)], stroke);
    }
}

pub(super) fn rules(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    for row in 0..3 {
        let y = 0.2 + 0.3 * row as f32;
        let tick = Rect::from_min_max(at(rect, 0.06, y - 0.1), at(rect, 0.26, y + 0.1));
        painter.rect_stroke(tick, 1.5, stroke, StrokeKind::Middle);
        painter.line_segment([at(rect, 0.42, y), at(rect, 0.94, y)], stroke);
    }
}
