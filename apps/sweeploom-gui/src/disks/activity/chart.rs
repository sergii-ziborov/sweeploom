//! The throughput card: read as an area, write as a line, a busy ribbon under the plot, the peak in
//! the title row and a full readout while the pointer is on the chart.
//!
//! A click on the 7-day chart zooms to the 24 hours that end with the clicked hour.

use eframe::egui::{self, Align2, Color32, FontId, Id, Rect, Sense, vec2};

use super::kpis::rate;
use super::series::{self, Range, Row};
use super::timefmt::{clock, long_day};
use super::view::Frame;
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets::series::{ChartEvent, Line, Style, TimeChart, Unit, plot_left, time_chart};

/// Height of the title row.
const TITLE_H: f32 = 20.0;
// The chart widget's plot margins (widgets_series_paint.rs): right, top, and the strip under the
// plot (axis labels, plus the ribbon and its gap). The left margin follows the labels (plot_left).
const PLOT_RIGHT: f32 = 8.0;
const PLOT_TOP: f32 = 6.0;
const PLOT_BELOW: f32 = 18.0;
const RIBBON_BELOW: f32 = 11.0;

/// The row nearest to `t`, if it is within two steps.
pub(super) fn nearest(rows: &[Row], t: f64, step: f64) -> Option<&Row> {
    rows.iter()
        .filter(|r| r.covered())
        .min_by(|a, b| {
            (f64::from(a.at) - t)
                .abs()
                .total_cmp(&(f64::from(b.at) - t).abs())
        })
        .filter(|r| (f64::from(r.at) - t).abs() <= 2.0 * step)
}

/// "14:02:31 · read 412 MB/s · write 3 MB/s · busy 96 % · 2.1 ms".
pub(super) fn readout(row: &Row, range: Range, offset: i64) -> String {
    let at = i64::from(row.at);
    let when = match range {
        Range::Live => clock(at, offset, true),
        Range::Day => clock(at, offset, false),
        Range::Week => format!(
            "{} {}",
            long_day((at + offset).div_euclid(86_400)),
            clock(at, offset, false)
        ),
    };
    let mut text = format!(
        "{when} \u{b7} read {} \u{b7} write {}",
        rate(row.read_bps),
        rate(row.write_bps)
    );
    if let Some(busy) = row.busy {
        text.push_str(&format!(" \u{b7} busy {busy:.0} %"));
    }
    if let Some(ms) = row.resp_ms {
        text.push_str(&format!(" \u{b7} {ms:.1} ms"));
    }
    text
}

/// "peak 412 MB/s at 14:02": the highest read plus write.
pub(super) fn peak(rows: &[Row], range: Range, offset: i64) -> Option<String> {
    let top = rows
        .iter()
        .filter(|r| r.covered())
        .max_by(|a, b| (a.read_bps + a.write_bps).total_cmp(&(b.read_bps + b.write_bps)))?;
    let at = i64::from(top.at);
    let when = if range == Range::Week {
        long_day((at + offset).div_euclid(86_400))
    } else {
        clock(at, offset, false)
    };
    Some(format!(
        "peak {} at {when}",
        rate(top.read_bps + top.write_bps)
    ))
}

/// Draw the title row and the chart in the card.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, f: &Frame) {
    let width = ui.available_width();
    let (title, _) = ui.allocate_exact_size(vec2(width, TITLE_H), Sense::hover());
    let read = series::line(&f.rows, |r| Some(r.read_bps as f32));
    let write = series::line(&f.rows, |r| Some(r.write_bps as f32));
    let busy = series::line(&f.rows, |r| r.busy);
    let has_busy = busy.iter().any(|(_, v)| v.is_some());
    let lines = [
        Line {
            label: "read",
            color: theme::tone(ui, Tone::Info),
            style: Style::Area,
            points: &read,
        },
        Line {
            label: "write",
            color: theme::tone(ui, Tone::Caution),
            style: Style::Line,
            points: &write,
        },
    ];
    let step = f.range.step_s();
    let chart = TimeChart {
        lines: &lines,
        t0: f64::from(f.t0),
        t1: f64::from(f.t1),
        step_s: step,
        y_max: None,
        unit: Unit::BytesPerSec,
        thresholds: &[],
        marks: &[],
        ribbon: has_busy.then_some(&busy),
    };
    let size = vec2(width, ui.available_height());
    let (plot_rect, event) = chart_rect_and_event(ui, &chart, size, has_busy);
    flash(app, ui, f, plot_rect);
    let hovered = match event {
        Some(ChartEvent::Hovered(t) | ChartEvent::Clicked(t)) => nearest(&f.rows, t, step),
        None => None,
    };
    let text = hovered.map_or_else(
        || peak(&f.rows, f.range, f.offset).unwrap_or_default(),
        |row| readout(row, f.range, f.offset),
    );
    paint_title(ui, title, &f.title, &text);
    if let Some(ChartEvent::Clicked(t)) = event
        && f.range == Range::Week
    {
        let hour = (t as u32) / 3600 * 3600;
        app.disks.activity.ui.zoom(hour, hour + 3600);
    }
}

/// Draw the chart and return the plot area it used.
fn chart_rect_and_event(
    ui: &mut egui::Ui,
    chart: &TimeChart<'_>,
    size: egui::Vec2,
    ribbon: bool,
) -> (Rect, Option<ChartEvent>) {
    let top_left = ui.cursor().min;
    let event = time_chart(ui, Id::new("disks-activity-chart-plot"), chart, size);
    let below = PLOT_BELOW + if ribbon { RIBBON_BELOW } else { 0.0 };
    let plot = Rect::from_min_max(
        top_left + vec2(plot_left(ui, chart), PLOT_TOP),
        top_left + vec2(size.x - PLOT_RIGHT, size.y - below),
    );
    (plot, event)
}

/// Light the hour a heatmap click zoomed to, fading over 1.2 s.
fn flash(app: &SweepLoomApp, ui: &egui::Ui, f: &Frame, plot: Rect) {
    let Some((hour, fade)) = app.disks.activity.ui.flashing() else {
        return;
    };
    let span = f64::from(f.t1 - f.t0).max(1.0);
    let x = |t: u32| plot.left() + plot.width() * ((f64::from(t) - f64::from(f.t0)) / span) as f32;
    let band = Rect::from_min_max(
        egui::pos2(x(hour).max(plot.left()), plot.top()),
        egui::pos2(x(hour + 3600).min(plot.right()), plot.bottom()),
    );
    if band.width() > 0.0 {
        let color: Color32 = theme::accent_soft().gamma_multiply(0.7 * fade);
        ui.painter().rect_filled(band, 2.0, color);
    }
    ui.ctx().request_repaint();
}

fn paint_title(ui: &egui::Ui, rect: Rect, title: &str, right: &str) {
    let painter = ui.painter().with_clip_rect(rect.expand2(vec2(0.0, 4.0)));
    let heading = format!("Throughput \u{b7} {title}");
    let galley = painter.layout_no_wrap(
        heading,
        FontId::proportional(13.0),
        ui.visuals().text_color(),
    );
    let used = galley.size().x + 12.0;
    painter.galley(
        egui::pos2(rect.left() + 4.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ui.visuals().text_color(),
    );
    // Legend and the readout, right-aligned in the space left of the heading.
    let mut x = rect.right() - 4.0;
    for (name, color) in [
        ("busy", theme::load(ui, 60.0)),
        ("write", theme::tone(ui, Tone::Caution)),
        ("read", theme::tone(ui, Tone::Info)),
    ] {
        let g = painter.layout_no_wrap(
            name.to_owned(),
            FontId::proportional(11.5),
            theme::muted(ui),
        );
        x -= g.size().x;
        painter.galley(
            egui::pos2(x, rect.center().y - g.size().y / 2.0),
            g,
            theme::muted(ui),
        );
        x -= 12.0;
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(x + 4.0, rect.center().y), vec2(8.0, 8.0)),
            2.0,
            color,
        );
        x -= 14.0;
    }
    if rect.width() - used - (rect.right() - x) > 80.0 {
        painter.text(
            egui::pos2(x - 6.0, rect.center().y),
            Align2::RIGHT_CENTER,
            right,
            FontId::proportional(12.0),
            theme::muted(ui),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(at: u32, read: f64, write: f64) -> Row {
        Row {
            at,
            secs: 1,
            read_bps: read,
            write_bps: write,
            busy: Some(96.0),
            resp_ms: Some(2.1),
            queue: None,
        }
    }

    #[test]
    fn the_readout_names_time_rates_busy_and_response() {
        let r = row(1_796_904_000 + 151, 412e6, 3e6);
        let text = readout(&r, Range::Live, 0);
        assert!(text.starts_with("12:02:31 \u{b7} read "), "{text}");
        assert!(
            text.contains("write ") && text.ends_with("busy 96 % \u{b7} 2.1 ms"),
            "{text}"
        );
        assert!(readout(&r, Range::Week, 0).starts_with("Thu 10 Dec 12:02"));
    }

    #[test]
    fn the_peak_is_the_highest_read_plus_write_with_its_time() {
        let rows = [
            row(1_796_904_000, 1e6, 1e6),
            row(1_796_904_060, 300e6, 1e6),
            row(1_796_904_120, 2e6, 0.0),
        ];
        let text = peak(&rows, Range::Day, 0).unwrap();
        assert!(
            text.starts_with("peak ") && text.ends_with("at 12:01"),
            "{text}"
        );
        assert_eq!(peak(&[], Range::Day, 0), None);
    }

    #[test]
    fn the_nearest_row_must_be_within_two_steps() {
        let rows = [row(100, 1.0, 1.0), row(160, 2.0, 2.0)];
        assert_eq!(nearest(&rows, 165.0, 60.0).map(|r| r.at), Some(160));
        assert_eq!(nearest(&rows, 400.0, 60.0), None);
    }
}
