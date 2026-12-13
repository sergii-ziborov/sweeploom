//! The chart painter: axes, grid, lines, areas, thresholds, marks, the load ribbon and the hover
//! readout. Pure data work is in the parent module.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2,
};

use super::{
    ChartEvent, Line, Style, TimeChart, Unit, nice_max, nice_max_bytes, runs, t_ticks, unit_label,
    y_ticks,
};
use crate::theme;

const LEFT: f32 = 46.0;
const BOTTOM: f32 = 18.0;
const RIBBON: f32 = 8.0;

/// Room left of the plot for the y-axis labels: at least 46 px, more when a label is wider (such as
/// "200.0 MB/s"), so no label is cut off.
pub fn plot_left(ui: &Ui, chart: &TimeChart<'_>) -> f32 {
    let font = FontId::proportional(10.5);
    let widest = y_ticks(y_max_of(chart), chart.unit)
        .into_iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap(label, font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    (widest + 8.0).max(LEFT)
}

/// Draw `chart` in `size`. Returns the hover or click time, if any.
pub fn time_chart(ui: &mut Ui, id: Id, chart: &TimeChart<'_>, size: Vec2) -> Option<ChartEvent> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let ribbon = if chart.ribbon.is_some() {
        RIBBON + 3.0
    } else {
        0.0
    };
    let plot = Rect::from_min_max(
        pos2(rect.left() + plot_left(ui, chart), rect.top() + 6.0),
        pos2(rect.right() - 8.0, rect.bottom() - BOTTOM - ribbon),
    );
    if plot.width() < 20.0 || plot.height() < 10.0 {
        return None;
    }
    let y_max = y_max_of(chart);
    let painter = ui.painter().with_clip_rect(rect);
    let x_of = |t: f64| {
        plot.left() + plot.width() * ((t - chart.t0) / (chart.t1 - chart.t0).max(1.0)) as f32
    };
    let y_of = |v: f32| plot.bottom() - plot.height() * (v / y_max).clamp(0.0, 1.0);
    grid(ui, &painter, plot, chart, y_max, &x_of, &y_of);
    for (value, color, label) in chart.thresholds.iter().map(|t| (t.value, t.color, t.label)) {
        let y = y_of(value);
        painter.extend(Shape::dashed_line(
            &[pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0_f32, color),
            5.0,
            4.0,
        ));
        painter.text(
            pos2(plot.right() - 2.0, y - 2.0),
            Align2::RIGHT_BOTTOM,
            label,
            FontId::proportional(10.5),
            color,
        );
    }
    for (t, label) in chart.marks {
        let x = x_of(*t);
        painter.vline(x, plot.y_range(), Stroke::new(1.0_f32, theme::muted(ui)));
        painter.text(
            pos2(x + 3.0, plot.top() + 1.0),
            Align2::LEFT_TOP,
            *label,
            FontId::proportional(10.5),
            theme::muted(ui),
        );
    }
    for line in chart.lines {
        draw_line(&painter, plot, chart, line, &x_of, &y_of);
    }
    if let Some(points) = chart.ribbon {
        draw_ribbon(ui, &painter, plot, chart, points, &x_of);
    }
    readout(ui, id, &response, plot, chart, y_max)
}

fn y_max_of(chart: &TimeChart<'_>) -> f32 {
    let data = chart
        .lines
        .iter()
        .flat_map(|line| line.points.iter().filter_map(|(_, v)| *v))
        .fold(0.0_f32, f32::max);
    chart
        .y_max
        .unwrap_or_else(|| match chart.unit {
            Unit::Percent => 100.0,
            Unit::BytesPerSec | Unit::Bytes => nice_max_bytes(data),
            _ => nice_max(data),
        })
        .max(f32::EPSILON)
}

fn grid(
    ui: &Ui,
    painter: &egui::Painter,
    plot: Rect,
    chart: &TimeChart<'_>,
    y_max: f32,
    x_of: &dyn Fn(f64) -> f32,
    y_of: &dyn Fn(f32) -> f32,
) {
    let faint = Stroke::new(1.0_f32, theme::border_strong(ui).gamma_multiply(0.35));
    let font = FontId::proportional(10.5);
    for (value, label) in y_ticks(y_max, chart.unit) {
        let y = y_of(value);
        painter.hline(plot.x_range(), y, faint);
        painter.text(
            pos2(plot.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            label,
            font.clone(),
            theme::muted(ui),
        );
    }
    for (t, label) in t_ticks(chart.t0, chart.t1, plot.width()) {
        let x = x_of(t);
        painter.vline(x, plot.y_range(), faint);
        let galley = painter.layout_no_wrap(label, font.clone(), theme::muted(ui));
        let left = tick_left(x, galley.size().x, plot.left(), plot.right());
        painter.galley(pos2(left, plot.bottom() + 3.0), galley, theme::muted(ui));
    }
}

/// The left edge of a time label of `width` centred on `x`, pushed inside `left..right` so a
/// tick at the plot's edge is never cut by the card.
pub(super) fn tick_left(x: f32, width: f32, left: f32, right: f32) -> f32 {
    (x - width / 2.0).min(right - width).max(left)
}

/// Points of one run, with a bucket's minimum and maximum kept when the run is denser than the plot.
fn thin(run: &[(f64, f32)], width_px: usize) -> Vec<(f64, f32)> {
    if run.len() <= width_px * 2 {
        return run.to_vec();
    }
    let points: Vec<(f64, Option<f32>)> = run.iter().map(|(t, v)| (*t, Some(*v))).collect();
    super::minmax_downsample(&points, width_px)
        .into_iter()
        .filter_map(|(t, range)| range.map(|(lo, hi)| [(t, lo), (t, hi)]))
        .flatten()
        .collect()
}

fn draw_line(
    painter: &egui::Painter,
    plot: Rect,
    chart: &TimeChart<'_>,
    line: &Line<'_>,
    x_of: &dyn Fn(f64) -> f32,
    y_of: &dyn Fn(f32) -> f32,
) {
    let width = plot.width().max(1.0) as usize;
    for run in runs(line.points, chart.step_s) {
        let points: Vec<Pos2> = thin(&run, width)
            .iter()
            .map(|(t, v)| pos2(x_of(*t), y_of(*v)))
            .collect();
        if points.len() < 2 {
            if let Some(p) = points.first() {
                painter.circle_filled(*p, 1.5, line.color);
            }
            continue;
        }
        match line.style {
            Style::Area => {
                painter.add(area(
                    &points,
                    plot.bottom(),
                    line.color.gamma_multiply(0.25),
                ));
                painter.add(Shape::line(points, Stroke::new(1.5_f32, line.color)));
            }
            Style::Line => {
                painter.add(Shape::line(points, Stroke::new(1.5_f32, line.color)));
            }
            Style::Dashed => painter.extend(Shape::dashed_line(
                &points,
                Stroke::new(1.5_f32, line.color),
                6.0,
                4.0,
            )),
            Style::MaxLine => {
                painter.add(Shape::line(
                    points,
                    Stroke::new(1.0_f32, line.color.gamma_multiply(0.7)),
                ));
            }
        }
    }
}

fn area(points: &[Pos2], base: f32, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for pair in points.windows(2) {
        let at = mesh.vertices.len() as u32;
        for (p, y) in [
            (pair[0], pair[0].y),
            (pair[1], pair[1].y),
            (pair[1], base),
            (pair[0], base),
        ] {
            mesh.colored_vertex(pos2(p.x, y), color);
        }
        mesh.add_triangle(at, at + 1, at + 2);
        mesh.add_triangle(at, at + 2, at + 3);
    }
    Shape::mesh(mesh)
}

fn draw_ribbon(
    ui: &Ui,
    painter: &egui::Painter,
    plot: Rect,
    chart: &TimeChart<'_>,
    points: &[(f64, Option<f32>)],
    x_of: &dyn Fn(f64) -> f32,
) {
    let top = plot.bottom() + BOTTOM - 4.0 + 3.0;
    let half =
        (chart.step_s as f32 * plot.width() / (chart.t1 - chart.t0).max(1.0) as f32 / 2.0).max(0.6);
    for (t, value) in points {
        let x = x_of(*t);
        let rect = Rect::from_min_max(pos2(x - half, top), pos2(x + half, top + RIBBON));
        let color = value.map_or_else(|| theme::inset(ui), |v| theme::load(ui, v));
        painter.rect_filled(rect, 0.0, color);
    }
}

/// Crosshair, a tooltip with the nearest value of every line, and the event to return.
fn readout(
    ui: &Ui,
    id: Id,
    response: &egui::Response,
    plot: Rect,
    chart: &TimeChart<'_>,
    y_max: f32,
) -> Option<ChartEvent> {
    let pointer = response.hover_pos().filter(|p| plot.contains(*p))?;
    let t = chart.t0 + (chart.t1 - chart.t0) * f64::from((pointer.x - plot.left()) / plot.width());
    ui.painter().vline(
        pointer.x,
        plot.y_range(),
        Stroke::new(1.0_f32, ui.visuals().text_color().gamma_multiply(0.6)),
    );
    let _ = (id, y_max);
    let nearest = |line: &Line<'_>| {
        line.points
            .iter()
            .filter_map(|(pt, v)| v.map(|v| ((pt - t).abs(), v)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(gap, _)| *gap <= chart.step_s * 2.0)
            .map(|(_, v)| v)
    };
    response.clone().on_hover_ui_at_pointer(|ui| {
        for line in chart.lines {
            let value =
                nearest(line).map_or_else(|| "no data".to_owned(), |v| unit_label(chart.unit, v));
            ui.label(format!("{}: {value}", line.label));
        }
    });
    Some(if response.clicked() {
        ChartEvent::Clicked(t)
    } else {
        ChartEvent::Hovered(t)
    })
}
