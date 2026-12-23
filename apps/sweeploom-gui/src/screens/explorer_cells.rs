//! The cells of one Explorer row.

use eframe::egui::{self, RichText};

use super::explorer_cols::Cols;
use super::explorer_rows::Line;
use crate::format::{format_bytes, thousands};
use crate::icons::{Glyph, TabGlyph};
use crate::scan_history::Source;
use crate::{theme, widgets};

fn kind_glyph(kind: &str) -> Glyph {
    let tab = |glyph| Glyph::Tab(glyph);
    if kind.starts_with("Project") {
        Glyph::Projects
    } else if kind == "Build output" || kind == "Dependencies" {
        tab(TabGlyph::Layers)
    } else if kind.starts_with("Package") {
        tab(TabGlyph::Package)
    } else if kind == "Cache" {
        tab(TabGlyph::AppCache)
    } else if kind.starts_with("AI models") {
        tab(TabGlyph::Model)
    } else if kind.starts_with("Archive") {
        tab(TabGlyph::Archive)
    } else if kind.starts_with("Docker") {
        tab(TabGlyph::Container)
    } else {
        Glyph::Explorer
    }
}

/// What one row needs to draw its cells.
pub(super) struct Cell<'a> {
    pub app_review: &'a [sweeploom_dev::ReviewRow],
    pub history: &'a crate::scan_history::ScanHistory,
    pub at: Option<u64>,
    pub cols: Cols,
    pub kind: &'a str,
}

impl Cell<'_> {
    /// Fill the row. Returns (arrow clicked, name clicked, name double-clicked).
    pub(super) fn fill(
        &self,
        row: &mut egui_extras::TableRow<'_, '_>,
        line: &Line,
        selected: &mut bool,
    ) -> (bool, bool, bool) {
        let (mut disclosed, mut clicked, mut double) = (false, false, false);
        row.col(|ui| {
            widgets::check(ui, selected);
        });
        row.col(|ui| {
            ui.add_space(line.depth as f32 * 12.0);
            if line.has_children {
                disclosed = widgets::disclose(ui, line.expanded, theme::accent());
            } else {
                ui.add_space(11.0);
            }
            crate::icons::show(ui, kind_glyph(self.kind), 14.0, theme::accent());
            let name = egui::Label::new(RichText::new(&line.name))
                .truncate()
                .sense(egui::Sense::click());
            let response = ui
                .add(name)
                .on_hover_text(name_hover(&line.name, &line.path));
            clicked = response.clicked();
            double = response.double_clicked();
            #[cfg(test)]
            if line.has_children {
                // The layout tests click where a folder's name was drawn.
                ui.ctx().data_mut(|data| {
                    let key = egui::Id::new(("test-folder-name", &line.path));
                    data.insert_temp(key, response.rect);
                    data.insert_temp(egui::Id::new("test-folder-name"), line.path.clone());
                });
            }
            if !line.parent.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&line.parent).small().color(theme::muted(ui)))
                        .truncate(),
                );
            }
        });
        row.col(|ui| {
            right(ui, |ui| {
                ui.label(format_bytes(line.bytes)).on_hover_text(format!(
                    "Size on disk: {}\nLogical size: {}\nSparse files and shared APFS blocks can differ from space freed.",
                    format_bytes(line.bytes),
                    format_bytes(line.logical_bytes)
                ));
            });
        });
        if self.cols.change {
            row.col(|ui| self.change(ui, line));
        }
        row.col(|ui| {
            ui.add(egui::Label::new(self.kind).truncate())
                .on_hover_text(self.kind);
        });
        if self.cols.safety {
            row.col(|ui| self.safety(ui, line));
        }
        if self.cols.files {
            row.col(|ui| {
                right(ui, |ui| {
                    ui.label(thousands(line.files));
                })
            });
        }
        (disclosed, clicked, double)
    }

    /// The size change since the previous comparable scan, or a quiet dash.
    fn change(&self, ui: &mut egui::Ui, line: &Line) {
        if self.history.get(Source::Explorer, &line.path).is_some() {
            crate::scan_history::trend_at(ui, self.history, Source::Explorer, &line.path, self.at);
        } else {
            ui.label(RichText::new("\u{2014}").color(theme::muted(ui)))
                .on_hover_text("This folder was not in an earlier scan.");
        }
    }

    /// Safe, Blocked: ... or Warning: ... from the review candidate with the same path.
    fn safety(&self, ui: &mut egui::Ui, line: &Line) {
        let Some(row) = self
            .app_review
            .iter()
            .find(|row| row.candidate.path == line.path)
        else {
            ui.label(RichText::new("\u{2014}").color(theme::muted(ui)))
                .on_hover_text("Not checked: Clean generated checks the project first.");
            return;
        };
        let (text, tone) = match super::project_facts::Chip::of(&row.candidate) {
            None => ("Safe".to_owned(), theme::Tone::Ok),
            Some(chip) if chip.blocked => (chip.label(), theme::Tone::Warn),
            Some(chip) => (chip.label(), theme::Tone::Caution),
        };
        let color = theme::tone(ui, tone);
        ui.add(egui::Label::new(RichText::new(&text).color(color)).truncate())
            .on_hover_text(format!(
                "{text}\nChecked when Clean generated last ran on this project; it checks again on every click."
            ));
    }
}

fn name_hover(name: &str, path: &std::path::Path) -> String {
    let shown = crate::format::short_path(path);
    match path.file_name().and_then(|file| file.to_str()) {
        Some(file) if file != name => format!("{name}\n{shown}"),
        _ => shown,
    }
}

/// Lay `add` out from the right edge of the cell.
pub(super) fn right(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
}
