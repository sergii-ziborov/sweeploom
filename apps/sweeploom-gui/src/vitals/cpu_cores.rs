//! CPU › Cores: a core-by-time heatmap (rows are logical cores in P-then-E order, columns the last
//! samples), with each core's load now, clock and parking on the right.

use std::collections::VecDeque;

use eframe::egui::{self, Rect, Sense, pos2, vec2};
use sweeploom_hostperf::CoreExtra;

use super::Focus;
use super::kit::{self, GAP};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::{self, cpu_cores::CoreHistory};

const LABEL_W: f32 = 44.0;
const NOW_W: f32 = 150.0;

/// Rows of the grid: one core each, or buckets of cores when rows would be under 3 pt.
struct Grid<'a> {
    rows: Vec<&'a [(String, usize)]>,
    row_h: f32,
    cols: usize,
    rect: Rect,
    plot: Rect,
}

impl Grid<'_> {
    fn cell_w(&self) -> f32 {
        self.plot.width() / self.cols as f32
    }
}

fn layout<'a>(order: &'a [(String, usize)], history: &CoreHistory, rect: Rect) -> Grid<'a> {
    let area = rect.height().max(1.0);
    let per_row = ((3.0 * order.len() as f32 / area).ceil() as usize).max(1);
    let rows: Vec<&[(String, usize)]> = order.chunks(per_row).collect();
    let row_h = if per_row > 1 {
        area / rows.len() as f32
    } else {
        (area / order.len().max(1) as f32).clamp(3.0, 14.0)
    };
    let cols = history
        .cores
        .iter()
        .map(VecDeque::len)
        .max()
        .unwrap_or(0)
        .max(1);
    let plot = Rect::from_min_max(
        pos2(rect.left() + LABEL_W, rect.top()),
        pos2(rect.right() - NOW_W, rect.bottom()),
    );
    Grid {
        rows,
        row_h,
        cols,
        rect,
        plot,
    }
}

fn summary(ui: &mut egui::Ui, history: &CoreHistory, order: &[(String, usize)], parked: usize) {
    let avg = |i: usize| {
        let s = &history.cores[i];
        s.iter().sum::<f32>() / s.len().max(1) as f32
    };
    let busiest = order.iter().max_by(|a, b| avg(a.1).total_cmp(&avg(b.1)));
    let coolest = order.iter().min_by(|a, b| avg(a.1).total_cmp(&avg(b.1)));
    widgets::row(ui, 22.0, |ui| {
        if let (Some(b), Some(c)) = (busiest, coolest) {
            widgets::caption(
                ui,
                format!(
                    "Busiest: {} avg {:.0} % · Coolest: {} avg {:.0} % · {parked} parked · last {} samples",
                    b.0,
                    avg(b.1),
                    c.0,
                    avg(c.1),
                    history.total.len()
                ),
            );
        }
        widgets::info_mark(
            ui,
            "Each row is a logical core, each column one sample (newest on the right). Warmer means busier. A parked core is one the power manager has put to sleep to save power.",
        );
    });
}

fn paint(ui: &egui::Ui, grid: &Grid<'_>, history: &CoreHistory, extra: &[CoreExtra]) {
    let painter = ui.painter_at(grid.rect);
    let every = ((12.0 / grid.row_h).ceil() as usize).max(1);
    let font = egui::FontId::proportional(grid.row_h.clamp(9.0, 12.0));
    for (r, chunk) in grid.rows.iter().enumerate() {
        let top = grid.plot.top() + r as f32 * grid.row_h;
        let series: Vec<_> = chunk.iter().map(|(_, i)| &history.cores[*i]).collect();
        for c in 0..grid.cols {
            let value = series
                .iter()
                .filter_map(|s| (c + s.len()).checked_sub(grid.cols).and_then(|k| s.get(k)))
                .copied()
                .fold(0.0_f32, f32::max);
            let cell = Rect::from_min_size(
                pos2(grid.plot.left() + c as f32 * grid.cell_w(), top),
                vec2(grid.cell_w() - 0.5, grid.row_h - 0.5),
            );
            painter.rect_filled(cell, 0.0, theme::load(ui, value));
        }
        if r % every != 0 {
            continue;
        }
        let (label, index) = &chunk[0];
        let y = top + grid.row_h / 2.0;
        let muted = theme::muted(ui);
        painter.text(
            pos2(grid.rect.left(), y),
            egui::Align2::LEFT_CENTER,
            label,
            font.clone(),
            muted,
        );
        let info = extra.iter().find(|c| c.index == *index);
        let clock = info.and_then(|c| c.clock_mhz).map_or(String::new(), |m| {
            format!(" · {:.2} GHz", f64::from(m) / 1000.0)
        });
        let park = if info.and_then(|c| c.parked) == Some(true) {
            " · parked"
        } else {
            ""
        };
        let text = format!("{:.0} %{clock}{park}", history.now(*index));
        let color = ui.visuals().text_color();
        painter.text(
            pos2(grid.plot.right() + 8.0, y),
            egui::Align2::LEFT_CENTER,
            text,
            font.clone(),
            color,
        );
    }
}

fn hover_text(grid: &Grid<'_>, history: &CoreHistory, at: egui::Pos2) -> String {
    let r = (((at.y - grid.plot.top()) / grid.row_h) as usize).min(grid.rows.len() - 1);
    let c = (((at.x - grid.plot.left()) / grid.cell_w()) as usize).min(grid.cols - 1);
    let ago = grid.cols - 1 - c;
    grid.rows[r]
        .iter()
        .map(|(label, i)| {
            let s = &history.cores[*i];
            let v = s
                .len()
                .checked_sub(1 + ago)
                .and_then(|k| s.get(k))
                .copied()
                .unwrap_or(0.0);
            format!("Core {label} · {ago} samples ago · {v:.0} %")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn cores(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let history = widgets::cpu_cores::history(ui.ctx());
    if history.cores.is_empty() {
        kit::empty(ui, "Per-core load appears after the second process sample.");
        return;
    }
    let order: Vec<(String, usize)> = history
        .groups()
        .into_iter()
        .flat_map(|(_, items)| items)
        .collect();
    let extra = app
        .vitals
        .latest()
        .map(|n| n.reading.cpu.cores.clone())
        .unwrap_or_default();
    let parked = extra.iter().filter(|c| c.parked == Some(true)).count();
    summary(ui, &history, &order, parked);
    ui.add_space(GAP);
    let focus = match app.vitals.focus() {
        Some(Focus::Core(i)) => Some(*i),
        _ => None,
    };
    let size = vec2(ui.available_width(), ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let grid = layout(&order, &history, rect);
    paint(ui, &grid, &history, &extra);
    for (r, chunk) in grid.rows.iter().enumerate() {
        if chunk.iter().any(|(_, i)| Some(*i) == focus) {
            let top = grid.plot.top() + r as f32 * grid.row_h;
            let outline = Rect::from_min_size(
                pos2(grid.plot.left(), top),
                vec2(grid.plot.width(), grid.row_h),
            );
            widgets::cells::select_outline(ui, outline);
        }
    }
    if let Some(at) = response.hover_pos().filter(|p| grid.plot.contains(*p)) {
        response.on_hover_text(hover_text(&grid, &history, at));
    }
}
