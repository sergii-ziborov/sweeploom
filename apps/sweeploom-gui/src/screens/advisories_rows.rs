//! Virtualized nested rows for the OSV explorer.

use eframe::egui::{self, RichText};
use sweeploom_osv::{Kind, Severity};

use super::explorer::{ExplorerState, Row, severity};
use crate::{theme, widgets};

const ROW_H: f32 = 32.0;

pub(super) fn show(
    ui: &mut egui::Ui,
    rows: &[Row],
    state: &mut ExplorerState,
    base: &std::path::Path,
) {
    let mut toggle = None;
    let mut select = None;
    ui.horizontal(|ui| {
        widgets::caption(ui, "Finding");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, "Resolution");
        });
    });
    virtualized(ui, rows.len(), |ui, index| {
        let row = &rows[index];
        ui.horizontal(|ui| {
            ui.set_height(ROW_H);
            ui.spacing_mut().item_spacing.x = theme::SM;
            ui.add_space(row.depth as f32 * 18.0);
            if let Some(hit) = &row.hit {
                let tone = tone(hit);
                let label = RichText::new(&row.label).color(theme::tone(ui, tone));
                let response = ui.add(
                    egui::Label::new(label)
                        .truncate()
                        .sense(egui::Sense::click()),
                );
                if response.clicked() {
                    select = Some(hit.clone());
                }
                response.on_hover_text(super::report::package_tip(hit, base));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(super::detail::fix_label(hit))
                                .small()
                                .color(theme::muted(ui)),
                        )
                        .truncate(),
                    );
                });
            } else {
                let folded = state.collapsed.contains(&row.key);
                let text = format!(
                    "{} {} ({})",
                    if folded { "▸" } else { "▾" },
                    row.label,
                    row.count
                );
                if ui
                    .add(egui::Label::new(RichText::new(text).strong()).sense(egui::Sense::click()))
                    .clicked()
                {
                    toggle = Some(row.key.clone());
                }
            }
        });
    });
    if let Some(key) = toggle {
        if !state.collapsed.remove(&key) {
            state.collapsed.insert(key);
        }
    }
    if let Some(hit) = select {
        state.selected = Some(hit);
    }
}

fn virtualized(ui: &mut egui::Ui, count: usize, mut render: impl FnMut(&mut egui::Ui, usize)) {
    let height = ui.available_height().max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("osv-explorer-rows")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, ROW_H, count, |ui, range| {
            for index in range {
                render(ui, index);
            }
        });
}

fn tone(hit: &sweeploom_osv::Hit) -> theme::Tone {
    if hit.kind == Kind::Unmaintained {
        return theme::Tone::Info;
    }
    match severity(hit) {
        Severity::Critical | Severity::High => theme::Tone::Warn,
        Severity::Medium => theme::Tone::Caution,
        Severity::Low => theme::Tone::Ok,
        Severity::Unknown => theme::Tone::Muted,
    }
}

#[cfg(test)]
#[path = "advisories_rows_tests.rs"]
mod tests;
