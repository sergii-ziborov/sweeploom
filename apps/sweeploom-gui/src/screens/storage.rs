//! Storage scan and Folder Inspector tree.

use eframe::egui::{self, RichText};
use egui_extras::Column;

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::sort::{Col, header_cell};
use crate::widgets::table_scroll_height;

use super::disk_map;
use super::explorer_rows::{self, Line};

#[path = "storage_header.rs"]
mod header;

pub fn ui_storage(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    header::header(app, ui);
    crate::folder_access_ui::onboarding(app, ui);
    let map = disk_map::toggle(ui);
    if map {
        crate::disk_history::recall_latest(app);
        if let Some(path) = disk_map::pick(ui, &app.volumes, &app.scan_root) {
            app.scan_root = path;
        }
        match app.inventory.as_ref() {
            Some(report) => {
                let volume = disk_map::volume_of(&report.root, &app.volumes);
                disk_map::show(ui, &report.tree, volume);
            }
            None => {
                ui.label(
                    "Pick a volume, then Scan. The map draws that walk. It does not start one on its own.",
                );
            }
        }
        return;
    }
    if app.inventory.is_some() {
        folder_table(app, ui);
    } else if app.scan_rx.is_none() {
        ui.label("Scan a folder to open the inspector. Symlinks are not followed.");
    }
}

fn folder_table(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut sort = app.sorts.explorer;
    let expanded = app.expanded_explorer.clone();
    let lines = {
        let Some(report) = &app.inventory else {
            return;
        };
        explorer_rows::visible_lines(&report.tree, sort, &expanded)
    };
    let (row_count, height) = (lines.len(), table_scroll_height(ui));
    let (mut toggle, mut picked, mut action) = (None, None, None);
    let mut selection = app.selected_explorer.clone();
    crate::widgets::table(ui, "explorer-grid")
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(34.0).resizable(false))
        .column(Column::remainder().at_least(160.0).clip(true))
        .column(Column::exact(110.0).clip(true))
        .column(Column::exact(100.0).clip(true))
        .column(Column::exact(120.0).clip(true))
        .column(Column::exact(108.0).clip(true))
        .column(Column::exact(72.0).clip(true))
        .header(30.0, |mut header| {
            header.col(|ui| {
                let mut all =
                    !lines.is_empty() && lines.iter().all(|line| selection.contains(&line.path));
                if crate::widgets::check(ui, &mut all).changed() {
                    for line in &lines {
                        if all {
                            selection.insert(line.path.clone());
                        } else {
                            selection.remove(&line.path);
                        }
                    }
                }
            });
            header.col(|ui| header_cell(ui, &mut sort, Col::Name, "Name"));
            header.col(|ui| header_cell(ui, &mut sort, Col::Size, "Size on disk"));
            header.col(|ui| {
                ui.strong("Change");
            });
            header.col(|ui| header_cell(ui, &mut sort, Col::Status, "Category"));
            header.col(|ui| {
                ui.strong("Git").on_hover_text("Ignored matches .gitignore and can be deleted. Not in Git, Untracked, and Git repo need a second look.");
            });
            header.col(|ui| header_cell(ui, &mut sort, Col::Procs, "Files"));
        })
        .body(|body| {
            body.rows(crate::widgets::TABLE_ROW, row_count, |mut row| {
                let Some(line) = lines.get(row.index()) else {
                    return;
                };
                let mut selected = selection.contains(&line.path);
                let (disclosed, clicked, double) = fill_line(
                    &mut row,
                    line,
                    &mut selected,
                    &app.scan_history,
                    app.inventory_at,
                );
                if disclosed && line.has_children {
                    toggle = Some(explorer_rows::path_key(&line.path));
                }
                if clicked {
                    selected = !selected;
                }
                if double && line.has_children {
                    toggle = Some(explorer_rows::path_key(&line.path));
                }
                if selected {
                    selection.insert(line.path.clone());
                } else {
                    selection.remove(&line.path);
                }
                row.response()
                    .context_menu(|ui| row_menu(ui, line, &mut action, &mut picked));
            });
        });
    app.sorts.explorer = sort;
    app.selected_explorer = selection;
    if let Some(action) = action {
        app.path_action(action);
    }
    if let Some(key) = toggle
        && !app.expanded_explorer.remove(&key)
    {
        app.expanded_explorer.insert(key);
    }
    if let Some(path) = picked {
        app.scan_root = path;
        app.run_scan();
    }
}

/// The row's context menu: the shared file actions, plus a scan of just this folder.
fn row_menu(
    ui: &mut egui::Ui,
    line: &Line,
    action: &mut Option<crate::disk_actions::PathAction>,
    picked: &mut Option<String>,
) {
    crate::disk_actions::menu_items(ui, &line.path, action, true);
    if !line.is_file && ui.button("Scan this folder").clicked() {
        *picked = Some(line.path.display().to_string());
        ui.close();
    }
}

fn fill_line(
    row: &mut egui_extras::TableRow<'_, '_>,
    line: &Line,
    selected: &mut bool,
    history: &crate::scan_history::ScanHistory,
    at: Option<u64>,
) -> (bool, bool, bool) {
    let name = line.name.clone();
    let size = format_bytes(line.bytes);
    let files = line.files.to_string();
    let category = line.category.label();
    let depth = line.depth;
    let glyph = category_glyph(line.category);
    let open = line.expanded;
    let can_open = line.has_children;
    let hover = name_hover(&name, &line.path);
    let mut disclosed = false;
    let mut clicked = false;
    let mut double = false;
    row.set_selected(*selected);
    row.col(|ui| {
        crate::widgets::check(ui, selected);
    });
    row.col(|ui| {
        ui.add_space(depth as f32 * 12.0);
        if can_open {
            disclosed = crate::widgets::disclose(ui, open, crate::theme::accent());
        } else {
            ui.add_space(11.0);
        }
        crate::icons::show(ui, glyph, 14.0, crate::theme::accent());
        let response = ui
            .add(
                egui::Label::new(RichText::new(name).size(15.0))
                    .truncate()
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(hover);
        clicked = response.clicked();
        double = response.double_clicked();
    });
    row.col(|ui| {
        ui.label(size).on_hover_text(format!("Size on disk: {}\nLogical size: {}\nSparse files and shared APFS blocks can differ from space freed.", format_bytes(line.bytes), format_bytes(line.logical_bytes)));
    });
    row.col(|ui| {
        if at.is_some() {
            crate::scan_history::trend_at(
                ui,
                history,
                crate::scan_history::Source::Explorer,
                &line.path,
                at,
            );
        } else {
            ui.label(
                RichText::new("Scanning…")
                    .small()
                    .color(crate::theme::muted(ui)),
            );
        }
    });
    row.col(|ui| {
        ui.label(category);
    });
    row.col(|ui| {
        let mark = sweeploom_dev::git_mark(&line.path, !line.is_file);
        let mut text = RichText::new(mark.label());
        if mark.cautious() {
            text = text.color(crate::theme::accent());
        } else if mark == sweeploom_dev::GitMark::Ignored {
            text = text.color(crate::theme::ok());
        }
        ui.label(text).on_hover_text(mark.tip());
    });
    row.col(|ui| {
        ui.label(files);
    });
    (disclosed, clicked, double)
}

fn category_glyph(_category: sweeploom_storage::PathCategory) -> crate::icons::Glyph {
    crate::icons::Glyph::Explorer
}

fn name_hover(name: &str, path: &std::path::Path) -> String {
    let shown = crate::format::short_path(path);
    match path.file_name().and_then(|file| file.to_str()) {
        Some(file) if file != name => format!("{name}\n{shown}"),
        _ => shown,
    }
}
