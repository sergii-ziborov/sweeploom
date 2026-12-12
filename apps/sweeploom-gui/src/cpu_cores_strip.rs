//! The compact per-core heat strip.

use std::collections::VecDeque;

use eframe::egui::{self, Sense};

use super::{CoreHistory, HISTORY, core_tip};
use crate::theme;

/// Compact heat strip: one row per core, time runs left to right (~1 s per column).
pub fn heat_strip(ui: &mut egui::Ui, history: &CoreHistory) {
    if history.cores.is_empty() {
        crate::widgets::caption(ui, "Per-core load appears after the second sample.");
        return;
    }
    let (row_h, gap, group_gap) = (10.0, 4.0, 10.0);
    let groups = history.groups();
    let rows: usize = groups.iter().map(|(_, cores)| cores.len()).sum();
    let height = rows as f32 * (row_h + gap) + (groups.len() - 1) as f32 * group_gap;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let font = egui::FontId::proportional(11.0);
    let muted = theme::muted(ui);
    let mut y = rect.top();
    let mut tip = None;
    for (_, cores) in &groups {
        for (label, index) in cores {
            let row = egui::Rect::from_min_size(
                egui::pos2(rect.left(), y),
                egui::vec2(rect.width(), row_h),
            );
            let painter = ui.painter();
            painter.text(
                row.left_center(),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                muted,
            );
            painter.text(
                row.right_center(),
                egui::Align2::RIGHT_CENTER,
                format!("{:.0}%", history.now(*index)),
                font.clone(),
                muted,
            );
            let bar = egui::Rect::from_min_max(
                egui::pos2(row.left() + 28.0, row.top()),
                egui::pos2(row.right() - 40.0, row.bottom()),
            );
            strip(ui, bar, history.cores.get(*index));
            if response
                .hover_pos()
                .is_some_and(|pos| row.expand2(egui::vec2(0.0, gap / 2.0)).contains(pos))
            {
                tip = Some(core_tip(label, history.cores.get(*index)));
            }
            y += row_h + gap;
        }
        y += group_gap;
    }
    if let Some(tip) = tip {
        response.on_hover_text(tip);
    }
}

fn strip(ui: &egui::Ui, rect: egui::Rect, series: Option<&VecDeque<f32>>) {
    ui.painter().rect_filled(rect, 2.0, theme::inset(ui));
    let Some(series) = series else {
        return;
    };
    let step = rect.width() / HISTORY as f32;
    let offset = HISTORY - series.len().min(HISTORY);
    for (n, value) in series.iter().enumerate() {
        let x = rect.left() + (offset + n) as f32 * step;
        let cell = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(x + step + 0.5, rect.bottom()),
        );
        ui.painter().rect_filled(cell, 0.0, theme::load(ui, *value));
    }
}
