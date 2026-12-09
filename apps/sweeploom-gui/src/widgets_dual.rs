//! Two-series area graph used for read and write rates.

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Stroke};

/// Screen points for `values` spread over `rect`, scaled so `top` reaches the top edge.
#[must_use]
pub fn series_points(rect: Rect, values: &[f32], top: f32) -> Vec<Pos2> {
    let top = if top > 0.0 { top } else { 1.0 };
    let last = values.len().saturating_sub(1).max(1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = rect.left() + rect.width() * index as f32 / last;
            let y = rect.bottom() - rect.height() * (value / top).clamp(0.0, 1.0);
            Pos2::new(x, y)
        })
        .collect()
}

/// Paint `a` as a filled area with an outline and `b` as a line over it.
///
/// `top` is the value drawn at the top edge. `area_color` fills under `a` and
/// its opaque form outlines it; `line_color` draws `b`, so the two series keep
/// distinct hues (read as an area in `Info`, write as a line in `Caution`).
pub fn paint_dual_series(
    ui: &egui::Ui,
    rect: Rect,
    a: &[f32],
    b: &[f32],
    top: f32,
    area_color: Color32,
    line_color: Color32,
) {
    let painter = ui.painter_at(rect);
    let upper = series_points(rect, a, top);
    if upper.len() >= 2 {
        let mut mesh = Mesh::default();
        for pair in upper.windows(2) {
            let base = mesh.vertices.len() as u32;
            for point in [pair[0], pair[1]] {
                mesh.colored_vertex(point, area_color);
            }
            mesh.colored_vertex(Pos2::new(pair[0].x, rect.bottom()), area_color);
            mesh.colored_vertex(Pos2::new(pair[1].x, rect.bottom()), area_color);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 2, base + 3);
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(
            upper,
            Stroke::new(1.5_f32, area_color.to_opaque()),
        ));
    }
    let lower = series_points(rect, b, top);
    if lower.len() >= 2 {
        painter.add(Shape::line(lower, Stroke::new(1.5_f32, line_color)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(110.0, 120.0))
    }

    #[test]
    fn points_span_the_rect_and_clamp_to_top() {
        let points = series_points(rect(), &[0.0, 5.0, 20.0], 10.0);
        assert_eq!(points[0], Pos2::new(10.0, 120.0));
        assert_eq!(points[1], Pos2::new(60.0, 70.0));
        assert_eq!(points[2], Pos2::new(110.0, 20.0));
    }

    #[test]
    fn empty_and_single_series_do_not_panic() {
        assert!(series_points(rect(), &[], 0.0).is_empty());
        assert_eq!(series_points(rect(), &[3.0], 0.0).len(), 1);
    }

    #[test]
    fn painting_runs_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                paint_dual_series(
                    ui,
                    rect(),
                    &[1.0, 3.0, 2.0],
                    &[0.5, 1.0, 1.5],
                    4.0,
                    Color32::from_rgba_unmultiplied(80, 160, 255, 70),
                    Color32::from_rgb(80, 160, 255),
                );
            });
        });
    }
}
