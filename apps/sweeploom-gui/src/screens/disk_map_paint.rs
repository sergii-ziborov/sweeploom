//! Sunburst painting. The arcs and their angles come from `disk_map_layout`.
//!
//! Fills are meshes, so a wide arc is bent into small quads instead of one big convex polygon.
//! Seams are drawn afterwards on top, so no background shows between rings.

use std::f32::consts::TAU;

use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Shape, Stroke};

use super::disk_map_layout::{Arc, Kind, Layout, hit, radii};
use crate::theme::{self, Tone};

/// Where the map sits on the page.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub centre: Pos2,
    pub radius: f32,
    pub rings: usize,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    Centre,
    Arc(usize),
}

/// The part of the map under `pos`, if any.
pub(super) fn pick(layout: &Layout, frame: Frame, pos: Pos2) -> Option<Picked> {
    let delta = pos - frame.centre;
    let distance = delta.length();
    if distance <= frame.radius * 0.30 {
        return Some(Picked::Centre);
    }
    let ring = radii(frame.radius, frame.rings)
        .iter()
        .position(|(inner, outer)| (*inner..*outer).contains(&distance))?;
    hit(layout, delta.y.atan2(delta.x), ring).map(Picked::Arc)
}

/// Paint the whole map: fills, seams, labels, the hover outline and the centre.
pub(super) fn draw(ui: &egui::Ui, frame: Frame, layout: &Layout, hover: Option<Picked>) {
    let painter = ui.painter();
    let rings = radii(frame.radius, frame.rings);
    for arc in &layout.arcs {
        let (inner, outer) = rings[arc.ring];
        painter.add(fill_mesh(frame.centre, inner, outer, arc, fill(ui, arc)));
    }
    let seam = Stroke::new(1.0_f32, theme::card_fill(ui));
    for arc in &layout.arcs {
        let (inner, outer) = rings[arc.ring];
        for angle in [arc.start, arc.end] {
            painter.line_segment(
                [
                    polar(frame.centre, inner, angle),
                    polar(frame.centre, outer, angle),
                ],
                seam,
            );
        }
        painter.add(Shape::line(edge(frame.centre, outer, arc), seam));
        if arc.ring == 0 {
            painter.add(Shape::line(edge(frame.centre, inner, arc), seam));
        }
    }
    for arc in &layout.arcs {
        let (inner, outer) = rings[arc.ring];
        label(ui, frame.centre, (inner, outer), arc, fill(ui, arc));
    }
    if let Some(Picked::Arc(index)) = hover {
        let arc = &layout.arcs[index];
        let (inner, outer) = rings[arc.ring];
        let mut path = edge(frame.centre, outer, arc);
        path.extend(edge(frame.centre, inner, arc).into_iter().rev());
        let ink = ui.visuals().text_color();
        painter.add(Shape::closed_line(path, Stroke::new(2.0_f32, ink)));
    }
    centre(ui, frame, layout, hover == Some(Picked::Centre));
}

fn centre(ui: &egui::Ui, frame: Frame, layout: &Layout, hot: bool) {
    let painter = ui.painter();
    let hole = frame.radius * 0.30;
    let inset = theme::card_fill(ui);
    painter.circle_filled(frame.centre, hole, inset);
    if hot {
        painter.circle_stroke(
            frame.centre,
            hole,
            Stroke::new(2.0_f32, ui.visuals().text_color()),
        );
    }
    let ink = ui.visuals().text_color();
    let name = elide(
        painter,
        &layout.centre_label,
        FontId::proportional(15.0),
        ink,
        &|width| width <= hole * 2.0 - 14.0,
    );
    painter.text(
        frame.centre - egui::vec2(0.0, 8.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(15.0),
        ink,
    );
    painter.text(
        frame.centre + egui::vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        crate::format::format_bytes(layout.centre_bytes),
        FontId::proportional(12.5),
        theme::muted(ui),
    );
}

fn fill(ui: &egui::Ui, arc: &Arc) -> Color32 {
    let card = theme::card_fill(ui);
    let base = theme::series(ui, arc.hue);
    match arc.kind {
        Kind::Folder => theme::lerp(base, card, 0.22 * arc.ring as f32),
        Kind::Files => theme::lerp(base, card, 0.45),
        Kind::Other => theme::series_rest(ui),
        Kind::Free => theme::inset(ui),
        Kind::Unread => theme::lerp(theme::tone(ui, Tone::Warn), card, 0.6),
    }
}

/// Quads of at most 1.5 degrees between two radii.
fn fill_mesh(centre: Pos2, inner: f32, outer: f32, arc: &Arc, color: Color32) -> Shape {
    let steps = ((arc.end - arc.start) / 1.5_f32.to_radians())
        .ceil()
        .max(1.0) as u32;
    let mut mesh = Mesh::default();
    for step in 0..=steps {
        let angle = arc.start + (arc.end - arc.start) * step as f32 / steps as f32;
        mesh.colored_vertex(polar(centre, outer, angle), color);
        mesh.colored_vertex(polar(centre, inner, angle), color);
    }
    for step in 0..steps {
        let at = step * 2;
        mesh.add_triangle(at, at + 1, at + 2);
        mesh.add_triangle(at + 1, at + 3, at + 2);
    }
    Shape::mesh(mesh)
}

/// The arc's edge at `radius`, as a polyline.
fn edge(centre: Pos2, radius: f32, arc: &Arc) -> Vec<Pos2> {
    let steps = ((arc.end - arc.start) / 3.0_f32.to_radians())
        .ceil()
        .max(1.0) as u32;
    (0..=steps)
        .map(|step| {
            let angle = arc.start + (arc.end - arc.start) * step as f32 / steps as f32;
            polar(centre, radius, angle)
        })
        .collect()
}

/// Horizontal name, only when its box lies inside the arc: it must fit the chord at the ring's
/// middle and the ring's width. A name that is too long is cut with an ellipsis.
fn label(ui: &egui::Ui, centre: Pos2, (inner, outer): (f32, f32), arc: &Arc, fill: Color32) {
    let painter = ui.painter();
    let font = FontId::proportional(11.0);
    let height = painter
        .layout_no_wrap("Ag".to_owned(), font.clone(), Color32::WHITE)
        .size()
        .y;
    let at = polar(centre, (inner + outer) / 2.0, (arc.start + arc.end) / 2.0);
    let fits = |width: f32| {
        in_sector(
            centre,
            at,
            (width + 6.0, height + 4.0),
            (inner, outer),
            (arc.start, arc.end),
        )
    };
    let ink = if luminance(fill) > 0.55 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let text = elide(painter, &arc.label, font.clone(), ink, &fits);
    if !text.is_empty() {
        painter.text(at, Align2::CENTER_CENTER, text, font, ink);
    }
}

/// True when the box of `size` centred on `at` lies between the two radii and the two angles.
fn in_sector(
    centre: Pos2,
    at: Pos2,
    size: (f32, f32),
    radii: (f32, f32),
    angles: (f32, f32),
) -> bool {
    let (half_w, half_h) = (size.0 / 2.0, size.1 / 2.0);
    for dx in [-half_w, 0.0, half_w] {
        for dy in [-half_h, 0.0, half_h] {
            let delta = at + egui::vec2(dx, dy) - centre;
            let distance = delta.length();
            if distance < radii.0 || distance > radii.1 {
                return false;
            }
            let mut angle = delta.y.atan2(delta.x);
            while angle < angles.0 {
                angle += TAU;
            }
            if angle > angles.1 {
                return false;
            }
        }
    }
    true
}

/// Fewest letters a cut name keeps before its ellipsis. Fewer says nothing ("Pr…", "n…").
const MIN_KEPT: usize = 4;

/// `text` cut with an ellipsis until `fits` accepts its width; empty when not even
/// [`MIN_KEPT`] letters and the ellipsis fit. A short name that fits whole is kept whole.
fn elide(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    ink: Color32,
    fits: &dyn Fn(f32) -> bool,
) -> String {
    let wide = |value: &str| {
        painter
            .layout_no_wrap(value.to_owned(), font.clone(), ink)
            .size()
            .x
    };
    if fits(wide(text)) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for keep in (MIN_KEPT..chars.len()).rev() {
        let cut: String = chars[..keep].iter().collect::<String>() + "…";
        if fits(wide(&cut)) {
            return cut;
        }
    }
    String::new()
}

fn luminance(color: Color32) -> f32 {
    (0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b()))
        / 255.0
}

fn polar(centre: Pos2, radius: f32, angle: f32) -> Pos2 {
    Pos2::new(
        centre.x + angle.cos() * radius,
        centre.y + angle.sin() * radius,
    )
}

#[cfg(test)]
#[path = "disk_map_paint_tests.rs"]
mod tests;
