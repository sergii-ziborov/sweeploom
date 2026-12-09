//! Second half of the tab glyph painters.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind};

use super::at;

fn arrow(painter: &egui::Painter, rect: Rect, from: (f32, f32), to: (f32, f32), stroke: Stroke) {
    let dir = if to.0 > from.0 { -1.0 } else { 1.0 };
    painter.line_segment([at(rect, from.0, from.1), at(rect, to.0, to.1)], stroke);
    painter.add(Shape::line(
        vec![
            at(rect, to.0 + 0.2 * dir, to.1 - 0.16),
            at(rect, to.0, to.1),
            at(rect, to.0 + 0.2 * dir, to.1 + 0.16),
        ],
        stroke,
    ));
}

pub(super) fn flows(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    arrow(painter, rect, (0.06, 0.3), (0.94, 0.3), stroke);
    arrow(painter, rect, (0.94, 0.7), (0.06, 0.7), stroke);
}

fn curve(painter: &egui::Painter, rect: Rect, y0: f32, y1: f32, stroke: Stroke) {
    let points = (0..=10)
        .map(|i| {
            let t = i as f32 / 10.0;
            let smooth = t * t * (3.0 - 2.0 * t);
            at(rect, t, y0 + (y1 - y0) * smooth)
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}

pub(super) fn sankey(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    curve(painter, rect, 0.18, 0.3, stroke);
    curve(painter, rect, 0.4, 0.78, stroke);
    curve(painter, rect, 0.7, 0.14, stroke);
    painter.line_segment([at(rect, 0.0, 0.1), at(rect, 0.0, 0.8)], stroke);
    painter.line_segment([at(rect, 1.0, 0.08), at(rect, 1.0, 0.86)], stroke);
}

fn arc(painter: &egui::Painter, center: Pos2, radius: f32, from: f32, stroke: Stroke) {
    let points = (0..=8)
        .map(|i| {
            let angle = std::f32::consts::PI * (from + 0.5 * i as f32 / 8.0);
            center + egui::vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}

pub(super) fn antenna(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    let top = at(rect, 0.5, 0.4);
    painter.circle_filled(top, rect.width() * 0.08, color);
    painter.line_segment([top, at(rect, 0.5, 0.96)], stroke);
    for radius in [0.26, 0.46] {
        arc(painter, top, rect.width() * radius, -0.25, stroke);
        arc(painter, top, rect.width() * radius, 0.75, stroke);
    }
}

pub(super) fn tab_pair(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let back = Rect::from_min_max(at(rect, 0.04, 0.3), at(rect, 0.64, 0.92));
    let front = Rect::from_min_max(at(rect, 0.36, 0.08), at(rect, 0.96, 0.7));
    painter.rect_stroke(back, 2.0, stroke, StrokeKind::Middle);
    painter.rect_stroke(front, 2.0, stroke, StrokeKind::Middle);
}

pub(super) fn bookmark(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    painter.add(Shape::closed_line(
        vec![
            at(rect, 0.24, 0.06),
            at(rect, 0.76, 0.06),
            at(rect, 0.76, 0.94),
            at(rect, 0.5, 0.68),
            at(rect, 0.24, 0.94),
        ],
        stroke,
    ));
}

pub(super) fn info(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    painter.circle_stroke(rect.center(), rect.width() * 0.44, stroke);
    painter.circle_filled(at(rect, 0.5, 0.3), 1.3, color);
    painter.line_segment([at(rect, 0.5, 0.46), at(rect, 0.5, 0.74)], stroke);
}

pub(super) fn close(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    painter.line_segment([at(rect, 0.18, 0.18), at(rect, 0.82, 0.82)], stroke);
    painter.line_segment([at(rect, 0.82, 0.18), at(rect, 0.18, 0.82)], stroke);
}

pub(super) fn copy(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let front = Rect::from_min_max(at(rect, 0.32, 0.3), at(rect, 0.94, 0.96));
    painter.rect_stroke(front, 2.0, stroke, StrokeKind::Middle);
    painter.add(Shape::line(
        vec![
            at(rect, 0.12, 0.7),
            at(rect, 0.06, 0.7),
            at(rect, 0.06, 0.04),
            at(rect, 0.64, 0.04),
            at(rect, 0.64, 0.3),
        ],
        stroke,
    ));
}

pub(super) fn lock(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let body = Rect::from_min_max(at(rect, 0.14, 0.46), at(rect, 0.86, 0.94));
    painter.rect_stroke(body, 2.0, stroke, StrokeKind::Middle);
    let mut points = vec![at(rect, 0.3, 0.46), at(rect, 0.3, 0.32)];
    for i in 0..=8 {
        let angle = std::f32::consts::PI * (1.0 + i as f32 / 8.0);
        let center = at(rect, 0.5, 0.32);
        points.push(center + egui::vec2(angle.cos(), angle.sin()) * rect.width() * 0.2);
    }
    points.push(at(rect, 0.7, 0.46));
    painter.add(Shape::line(points, stroke));
}

pub(super) fn folder_open(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    painter.add(Shape::line(
        vec![
            at(rect, 0.04, 0.88),
            at(rect, 0.04, 0.12),
            at(rect, 0.4, 0.12),
            at(rect, 0.5, 0.28),
            at(rect, 0.84, 0.28),
            at(rect, 0.84, 0.46),
        ],
        stroke,
    ));
    painter.add(Shape::closed_line(
        vec![
            at(rect, 0.04, 0.88),
            at(rect, 0.22, 0.46),
            at(rect, 0.98, 0.46),
            at(rect, 0.8, 0.88),
        ],
        stroke,
    ));
}

pub(super) fn pause(painter: &egui::Painter, rect: Rect, color: Color32) {
    for x in [0.2, 0.58] {
        let bar = Rect::from_min_max(at(rect, x, 0.14), at(rect, x + 0.22, 0.86));
        painter.rect_filled(bar, 1.0, color);
    }
}

pub(super) fn legend(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    for y in [0.2, 0.5, 0.8] {
        let swatch = Rect::from_center_size(
            at(rect, 0.14, y),
            egui::vec2(rect.width() * 0.2, rect.width() * 0.2),
        );
        painter.rect_filled(swatch, 1.0, color);
        painter.line_segment([at(rect, 0.4, y), at(rect, 0.94, y)], stroke);
    }
}
