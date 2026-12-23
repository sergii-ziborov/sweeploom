//! Compact severity and ecosystem charts painted from the current report.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, vec2};
use sweeploom_osv::Severity;

use super::super::explorer::{Summary, severity_label};
use crate::{theme, widgets};

pub(super) fn show(ui: &mut egui::Ui, summary: &Summary) {
    let tight = widgets::fit::page_tier(ui.ctx()) == widgets::fit::Tier::Tight;
    let height = if tight { 36.0 } else { 66.0 };
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let split = (width * 0.52).clamp(220.0, 520.0).min(width);
    severity_bar(
        ui,
        Rect::from_min_size(rect.min, vec2(split - 12.0, height)),
        summary,
    );
    ecosystems(
        ui,
        Rect::from_min_size(
            Pos2::new(rect.left() + split, rect.top()),
            vec2((width - split).max(0.0), height),
        ),
        summary,
    );
}

fn severity_bar(ui: &egui::Ui, rect: Rect, summary: &Summary) {
    text(
        ui,
        rect.left_top(),
        "Vulnerabilities by severity",
        theme::muted(ui),
    );
    let bar = Rect::from_min_size(rect.min + vec2(0.0, 22.0), vec2(rect.width(), 12.0));
    ui.painter().rect(
        bar,
        3.0,
        theme::inset(ui),
        Stroke::NONE,
        egui::StrokeKind::Inside,
    );
    let total = summary.vulnerabilities.max(1) as f32;
    let mut x = bar.left();
    for value in [
        Severity::Critical,
        Severity::High,
        Severity::Medium,
        Severity::Low,
        Severity::Unknown,
    ] {
        let count = summary.severities.get(&value).copied().unwrap_or(0);
        let width = if summary.vulnerabilities == 0 {
            0.0
        } else {
            bar.width() * count as f32 / total
        };
        let segment = Rect::from_min_size(Pos2::new(x, bar.top()), vec2(width, bar.height()));
        ui.painter().rect_filled(segment, 0.0, color(ui, value));
        x += width;
    }
    let legend = [
        Severity::Critical,
        Severity::High,
        Severity::Medium,
        Severity::Low,
        Severity::Unknown,
    ]
    .into_iter()
    .map(|value| {
        format!(
            "{} {}",
            severity_label(value),
            summary.severities.get(&value).copied().unwrap_or(0)
        )
    })
    .collect::<Vec<_>>()
    .join("  ");
    if rect.height() >= 60.0 {
        text(
            ui,
            rect.left_top() + vec2(0.0, 44.0),
            &legend,
            theme::muted(ui),
        );
    }
}

fn ecosystems(ui: &egui::Ui, rect: Rect, summary: &Summary) {
    text(ui, rect.left_top(), "Affected ecosystems", theme::muted(ui));
    let maximum = summary
        .ecosystems
        .values()
        .copied()
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let shown = if rect.height() < 60.0 { 1 } else { 3 };
    for (index, (name, count)) in summary.ecosystems.iter().take(shown).enumerate() {
        let y = rect.top() + 21.0 + index as f32 * 15.0;
        text(ui, Pos2::new(rect.left(), y), name, theme::muted(ui));
        let start = rect.left() + 82.0;
        let width = (rect.width() - 116.0).max(0.0);
        let bar = Rect::from_min_size(
            Pos2::new(start, y + 2.0),
            vec2(width * *count as f32 / maximum, 9.0),
        );
        ui.painter().rect_filled(bar, 3.0, theme::series(ui, index));
        text(
            ui,
            Pos2::new(rect.right() - 24.0, y),
            &count.to_string(),
            theme::muted(ui),
        );
    }
}

fn color(ui: &egui::Ui, severity: Severity) -> Color32 {
    match severity {
        Severity::Critical => ui.visuals().error_fg_color,
        Severity::High => theme::tone(ui, theme::Tone::Warn),
        Severity::Medium => theme::tone(ui, theme::Tone::Caution),
        Severity::Low => theme::tone(ui, theme::Tone::Ok),
        Severity::Unknown => theme::series_rest(ui),
    }
}

fn text(ui: &egui::Ui, at: Pos2, text: &str, color: Color32) {
    ui.painter().text(
        at,
        Align2::LEFT_TOP,
        text,
        FontId::proportional(11.5),
        color,
    );
}
