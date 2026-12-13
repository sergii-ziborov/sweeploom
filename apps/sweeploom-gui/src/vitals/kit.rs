//! Building blocks every modal body shares: KPI boxes, a history chart card with the range
//! control, and the facts table where every value carries a plain one-line explanation.

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use egui_extras::Column;

use super::Range;
use super::history::{Pick, Rings};
use crate::theme::{self, Tone};
use crate::widgets::series::{Line, Style, TimeChart, Unit, time_chart};
use crate::widgets::{self, TABLE_ROW};

/// Height of a KPI row.
pub(super) const KPI_H: f32 = 56.0;
/// Gap between blocks.
pub(super) const GAP: f32 = 8.0;
/// Title row of a chart card: as tall as the range control in it.
pub(super) const TITLE_H: f32 = 28.0;

/// One number in a KPI row.
pub(super) struct Kpi {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
    pub help: &'static str,
    pub tone: Tone,
}

/// A KPI with neutral tone.
pub(super) fn kpi(label: &'static str, value: String, sub: String, help: &'static str) -> Kpi {
    Kpi {
        label,
        value,
        sub,
        help,
        tone: Tone::Neutral,
    }
}

/// Equal boxes across the width; hover explains each.
pub(super) fn kpis(ui: &mut egui::Ui, items: &[Kpi]) {
    let n = items.len().max(1) as f32;
    let width = (ui.available_width() - GAP * (n - 1.0)) / n;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), KPI_H), Sense::hover());
    for (i, item) in items.iter().enumerate() {
        let rect = egui::Rect::from_min_size(
            row.min + vec2(i as f32 * (width + GAP), 0.0),
            vec2(width, KPI_H),
        );
        ui.painter()
            .rect_filled(rect, theme::RADIUS as f32, theme::inset(ui));
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 6.0))));
        child.set_clip_rect(rect);
        child.spacing_mut().item_spacing.y = 0.0;
        child.label(RichText::new(item.label).size(12.0).color(theme::muted(ui)));
        let color = if item.tone == Tone::Neutral {
            ui.visuals().strong_text_color()
        } else {
            theme::tone(ui, item.tone)
        };
        child.add(
            egui::Label::new(RichText::new(&item.value).size(17.0).strong().color(color))
                .truncate(),
        );
        child.add(
            egui::Label::new(RichText::new(&item.sub).size(11.5).color(theme::muted(ui)))
                .truncate(),
        );
        ui.interact(rect, ui.id().with(("kpi", i)), Sense::hover())
            .on_hover_text(item.help);
    }
}

/// One series of a history chart.
#[derive(Clone, Copy)]
pub(super) struct Series {
    pub label: &'static str,
    pub pick: Pick,
    pub style: Style,
    pub color: egui::Color32,
}

/// What a history chart draws.
pub(super) struct ChartSpec<'a> {
    pub title: &'a str,
    pub help: &'a str,
    pub lines: &'a [Series],
    pub unit: Unit,
    pub y_max: Option<f32>,
    /// Total height including the title row.
    pub height: f32,
}

/// A title row with the range control, then a time chart of `spec.height` in total.
pub(super) fn history_chart(ui: &mut egui::Ui, range: &mut Range, rings: &Rings, spec: &ChartSpec) {
    let ChartSpec {
        title,
        help,
        lines,
        unit,
        y_max,
        height,
    } = *spec;
    widgets::row(ui, TITLE_H, |ui| {
        ui.label(RichText::new(title).size(13.5).strong());
        widgets::info_mark(ui, help);
        if lines.len() > 1 {
            super::legend::draw(ui, lines.iter().map(|s| (s.label, s.color, s.style)));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let options = [Range::Week, Range::Day, Range::Recent].map(|r| (r, r.label()));
            let mut pick = *range;
            widgets::segmented(ui, &mut pick, &options);
            *range = pick;
        });
    });
    let now = rings.fast.iter().next_back().map_or_else(now_s, |p| p.at);
    let data: Vec<Vec<(f64, Option<f32>)>> = lines
        .iter()
        .map(|s| rings.series(*range, now, s.pick))
        .collect();
    let drawn: Vec<Line<'_>> = lines
        .iter()
        .zip(&data)
        .map(|(s, points)| Line {
            label: s.label,
            color: s.color,
            style: s.style,
            points,
        })
        .collect();
    let chart = TimeChart {
        lines: &drawn,
        t0: f64::from(now.saturating_sub(range.span_s())),
        t1: f64::from(now),
        step_s: range.step_s(),
        y_max,
        unit,
        thresholds: &[],
        marks: &[],
        ribbon: None,
    };
    let size = vec2(ui.available_width(), (height - TITLE_H).max(40.0));
    let _ = time_chart(ui, ui.id().with(("chart", title)), &chart, size);
}

/// Unix seconds now.
pub(super) fn now_s() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32)
}

/// One row of a facts table. A row with an empty `value` is a group heading.
pub(super) struct Fact {
    pub label: String,
    pub value: String,
    pub help: &'static str,
    pub tone: Tone,
}

/// A fact with neutral tone.
pub(super) fn fact(label: impl Into<String>, value: impl Into<String>, help: &'static str) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        help,
        tone: Tone::Neutral,
    }
}

/// A group heading inside a facts table.
pub(super) fn group(label: &str) -> Fact {
    fact(label, "", "")
}

/// Label, value and what it means, as the trailing block (it scrolls inside itself).
pub(super) fn facts(ui: &mut egui::Ui, id: &str, rows: &[Fact]) {
    super::rows::trailing(ui, |ui, body| {
        let label_w = (ui.available_width() * 0.3).clamp(150.0, 260.0);
        widgets::table(ui, id)
            .striped(true)
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(label_w).clip(true))
            .column(Column::exact(150.0).clip(true))
            .column(Column::remainder().clip(true))
            .header(TABLE_ROW, |mut head| {
                for name in ["What", "Now", "What it means"] {
                    head.col(|ui| {
                        ui.label(RichText::new(name).size(12.0).color(theme::muted(ui)));
                    });
                }
            })
            .body(|body| {
                body.rows(TABLE_ROW, rows.len(), |mut row| {
                    let Some(item) = rows.get(row.index()) else {
                        return;
                    };
                    if item.value.is_empty() && item.help.is_empty() {
                        row.col(|ui| {
                            ui.label(RichText::new(&item.label).size(12.5).strong());
                        });
                        row.col(|_| {});
                        row.col(|_| {});
                        return;
                    }
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&item.label).size(13.0)).truncate());
                    });
                    row.col(|ui| {
                        let color = if item.tone == Tone::Neutral {
                            ui.visuals().strong_text_color()
                        } else {
                            theme::tone(ui, item.tone)
                        };
                        ui.add(
                            egui::Label::new(RichText::new(&item.value).size(13.0).color(color))
                                .truncate(),
                        );
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(item.help).size(12.0).color(theme::muted(ui)),
                            )
                            .truncate(),
                        )
                        .on_hover_text(item.help);
                    });
                });
            });
    });
}

/// Bytes, or "—" when unknown.
pub(super) fn bytes(value: Option<u64>) -> String {
    value.map_or_else(|| "—".to_owned(), crate::format::format_bytes)
}

/// A rate in bytes per second.
pub(super) fn rate(bps: f64) -> String {
    format!("{}/s", crate::format::format_bytes(bps.max(0.0) as u64))
}

/// A count per second.
pub(super) fn per_s(value: Option<f64>) -> String {
    value.map_or_else(
        || "—".to_owned(),
        |v| format!("{} /s", group_digits(v.round() as u64)),
    )
}

/// 1234567 as "1,234,567".
pub(super) fn group_digits(value: u64) -> String {
    let text = value.to_string();
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i > 0 && (text.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A percent, or "—".
pub(super) fn pct(value: Option<f32>) -> String {
    value.map_or_else(|| "—".to_owned(), |v| format!("{v:.1} %"))
}

/// A clock in MHz as GHz, or "—".
pub(super) fn ghz(mhz: Option<u32>) -> String {
    mhz.map_or_else(
        || "—".to_owned(),
        |m| format!("{:.2} GHz", f64::from(m) / 1000.0),
    )
}

/// Seconds as "3 d 4 h" / "5 h 12 min" / "42 min".
pub(super) fn span(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

/// An empty-state line in the body.
pub(super) fn empty(ui: &mut egui::Ui, text: &str) {
    ui.add_space(GAP);
    widgets::caption(ui, text);
}
