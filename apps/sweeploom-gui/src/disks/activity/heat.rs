//! The heatmap card: when the disks are busy, hour of day by day.
//!
//! Cells use the shared grid grammar (`widgets::cells`): quantized ramps, `inset` for no data, a
//! dotted border for an hour SweepLoom saw only partly, text-color outline on hover, an accent
//! outline on the hour the chart was zoomed to. Numbers appear only in the tooltip.

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, vec2,
};

use super::heat_model::{self, COLS, Grid, Kind, Metric, Mode, ROWS};
use super::timefmt::{DAYS, long_day};
use super::view::Frame;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::{self, cells, cells::CellFill, fit::Tier, series::nice_max_bytes};

/// Width of the row labels.
const LABEL_W: f32 = 40.0;
const HEADER_H: f32 = 14.0;
const LEGEND_H: f32 = 20.0;
const TITLE_H: f32 = 28.0;

/// "Tue 9 Dec, 14:00-15:00", then "3.2 GB read, 1.1 GB written, busy 23 %, response 0.6 ms" and
/// "SweepLoom saw 48 of 60 min"; a blank cell says SweepLoom was not running.
pub(super) fn tooltip(grid: &Grid, row: usize, col: usize) -> String {
    let when = if grid.typical {
        format!("{} {col:02}:00-{:02}:00", DAYS[row], (col + 1) % 24)
    } else {
        let day = grid
            .days
            .get(row)
            .map_or_else(String::new, |d| long_day(*d));
        format!("{day}, {col:02}:00-{:02}:00", (col + 1) % 24)
    };
    let Some(cell) = grid.at(row, col) else {
        return format!("{when}\nNo data: SweepLoom was not running.");
    };
    let mut text = format!(
        "{when}\n{} read \u{b7} {} written",
        format_bytes(cell.read as u64),
        format_bytes(cell.write as u64)
    );
    if let Some(busy) = cell.busy {
        text.push_str(&format!(" \u{b7} busy {busy:.0} %"));
    }
    if let Some(ms) = cell.resp_ms {
        text.push_str(&format!(" \u{b7} response {ms:.1} ms"));
    }
    let seen = (cell.secs / 60.0).round() as u32;
    if grid.typical {
        text.push_str(&format!(
            "\nThe mean of {} hours, SweepLoom saw {seen} of 60 min of each",
            cell.samples
        ));
    } else {
        text.push_str(&format!("\nSweepLoom saw {seen} of 60 min"));
    }
    text
}

/// The cell under `pos` in a grid drawn into `area` (below the hour header).
pub(super) fn cell_at(area: Rect, pos: Pos2) -> Option<(usize, usize)> {
    let grid = Rect::from_min_max(area.min + vec2(LABEL_W, 0.0), area.max);
    if !grid.contains(pos) {
        return None;
    }
    let col = ((pos.x - grid.left()) / grid.width() * COLS as f32) as usize;
    let row = ((pos.y - grid.top()) / grid.height() * ROWS as f32) as usize;
    Some((row.min(ROWS - 1), col.min(COLS - 1)))
}

fn title(mode: Mode) -> &'static str {
    match mode {
        Mode::Last7 => "When it's busy \u{b7} last 7 days",
        Mode::Typical => "When it's busy \u{b7} typical week",
    }
}

fn title_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let state = &mut app.disks.activity.ui;
    let wide = ui.available_width() >= 430.0;
    widgets::row(ui, TITLE_H, |ui| {
        if wide {
            ui.label(egui::RichText::new(title(state.mode)).size(13.0).strong());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::segmented(
                ui,
                &mut state.metric,
                &[(Metric::Bytes, "Bytes"), (Metric::Busy, "Busy")],
            );
            widgets::segmented(
                ui,
                &mut state.mode,
                &[(Mode::Last7, "7 days"), (Mode::Typical, "Typical")],
            );
        });
    });
}

/// Draw the card's content.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, f: &Frame) {
    title_row(app, ui);
    let act = &app.disks.activity;
    let (mode, metric) = (act.ui.mode, act.ui.metric);
    let key = act
        .ui
        .disk
        .as_deref()
        .filter(|k| act.series.iter().any(|r| r.key == *k));
    let picked = super::series::pick(&act.series, key);
    let grid = match mode {
        Mode::Last7 => heat_model::last7(&picked, f.now, f.offset),
        Mode::Typical => heat_model::typical(&picked, f.now, f.offset),
    };
    let max = nice_max_bytes(grid.max_bytes() as f32).into();
    let rest = ui.available_height() - HEADER_H - LEGEND_H;
    let cell_h = (rest / ROWS as f32).clamp(10.0, 22.0);
    let size = vec2(ui.available_width(), HEADER_H + cell_h * ROWS as f32);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let area = Rect::from_min_max(rect.min + vec2(0.0, HEADER_H), rect.max);
    paint(app, ui, &grid, area, (metric, max, f.tier));
    let hovered = response.hover_pos().and_then(|p| cell_at(area, p));
    if let Some((row, col)) = hovered {
        cells::hover_outline(
            ui,
            heat_model::cell_rect(area, LABEL_W, gap(f.tier), row, col),
        );
        response
            .clone()
            .on_hover_text_at_pointer(tooltip(&grid, row, col));
        let zoomable = !grid.typical && heat_model::kind(grid.at(row, col)) != Kind::Blank;
        if response.clicked()
            && zoomable
            && let Some(cell) = grid.at(row, col)
        {
            app.disks.activity.ui.zoom(cell.start, cell.start + 3600);
        }
    }
    ui.add_space(4.0);
    legend(ui, metric, max);
}

const fn gap(tier: Tier) -> f32 {
    if matches!(tier, Tier::Tight) {
        2.0
    } else {
        3.0
    }
}

fn paint(
    app: &SweepLoomApp,
    ui: &egui::Ui,
    grid: &Grid,
    area: Rect,
    (metric, max, tier): (Metric, f64, Tier),
) {
    let painter = ui.painter();
    let muted = theme::muted(ui);
    let g = gap(tier);
    for hour in (0..COLS).step_by(3) {
        let r = heat_model::cell_rect(area, LABEL_W, g, 0, hour);
        painter.text(
            egui::pos2(r.center().x, area.top() - HEADER_H / 2.0),
            Align2::CENTER_CENTER,
            hour.to_string(),
            FontId::proportional(11.0),
            muted,
        );
    }
    let flash = app.disks.activity.ui.flashing().map(|(h, _)| h);
    for row in 0..ROWS {
        let r = heat_model::cell_rect(area, LABEL_W, g, row, 0);
        painter.text(
            egui::pos2(area.left(), r.center().y),
            Align2::LEFT_CENTER,
            &grid.labels[row],
            FontId::proportional(11.0),
            muted,
        );
        for col in 0..COLS {
            let rect = heat_model::cell_rect(area, LABEL_W, g, row, col);
            let cell = grid.at(row, col);
            let fill: CellFill = heat_model::fill(cell, metric, max);
            cells::paint_cell(ui, rect, fill);
            if heat_model::kind(cell) == Kind::Partial {
                dotted(ui, rect);
            }
            if grid.current == Some((row, col)) {
                painter.rect_stroke(
                    rect,
                    2.0,
                    Stroke::new(1.5_f32, theme::accent()),
                    StrokeKind::Outside,
                );
            }
            if cell.is_some_and(|c| Some(c.start) == flash) {
                cells::select_outline(ui, rect);
            }
        }
    }
}

/// A faint dotted border: an hour SweepLoom saw only partly.
fn dotted(ui: &egui::Ui, rect: Rect) {
    let stroke = Stroke::new(1.0_f32, theme::muted(ui).gamma_multiply(0.8));
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    ui.painter()
        .extend(Shape::dashed_line(&corners, stroke, 1.5, 2.0));
}

/// Swatches with the real units at both ends, then "no data".
fn legend(ui: &mut egui::Ui, metric: Metric, max: f64) {
    let (low, high) = match metric {
        Metric::Bytes => ("0".to_owned(), format!("{}+", format_bytes(max as u64))),
        Metric::Busy => ("0".to_owned(), "83 %+".to_owned()),
    };
    let muted = theme::muted(ui);
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), LEGEND_H - 4.0), Sense::hover());
    let painter = ui.painter();
    let font = FontId::proportional(11.0);
    let mut x = rect.left();
    let mid = rect.center().y;
    let text = |p: &egui::Painter, x: f32, s: &str| {
        let g = p.layout_no_wrap(s.to_owned(), font.clone(), muted);
        let w = g.size().x;
        p.galley(egui::pos2(x, mid - g.size().y / 2.0), g, muted);
        w
    };
    x += text(painter, x, &low) + 6.0;
    for step in 0..cells::STEPS {
        let fill = match metric {
            Metric::Bytes => CellFill::Step(step),
            Metric::Busy => CellFill::Load(step),
        };
        cells::paint_cell(
            ui,
            Rect::from_min_size(egui::pos2(x, mid - 4.0), vec2(14.0, 8.0)),
            fill,
        );
        x += 16.0;
    }
    x += 4.0 + text(painter, x, &high) + 14.0;
    cells::paint_cell(
        ui,
        Rect::from_min_size(egui::pos2(x, mid - 4.0), vec2(14.0, 8.0)),
        CellFill::None,
    );
    text(painter, x + 18.0, "no data");
}
