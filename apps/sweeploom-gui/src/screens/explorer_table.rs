//! The Explorer table: the tree for All, a flat list of matches for every other chip.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui;
use egui_extras::Column;

use super::explorer_cells::{Cell, right};
pub(crate) use super::explorer_cols::lines;
use super::explorer_cols::{Cols, any_checked, columns};
use super::explorer_filter::{Filter, kind_label};
use super::explorer_rows::{self, Line, ROW_CAP};
use crate::app::SweepLoomApp;
use crate::sort::{Col, Sort, header_cell};
use crate::widgets;

/// What a frame's table changed, applied once the table is drawn.
#[derive(Default)]
struct Edits {
    toggle: Option<String>,
    scan: Option<String>,
    action: Option<crate::disk_actions::PathAction>,
}

/// The table, `max_height` tall when the page has more below it (tool chips).
pub(super) fn draw(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    filter: Filter,
    max_height: Option<f32>,
) {
    let rows = lines(app, filter);
    if rows.rows.is_empty() {
        // A tool chip without disk folders has its own table below; that is not an empty list.
        if !matches!(filter, Filter::Tool(_) | Filter::AiModels) {
            super::explorer_summary::no_matches(app, ui, filter);
        }
        return;
    }
    let checked = any_checked(app, &rows.rows);
    let cols = columns(app, filter, ui.available_width(), checked);
    let (mut sort, mut selection) = (app.sorts.explorer, app.selected_explorer.clone());
    let mut edits = Edits::default();
    let height = max_height.unwrap_or_else(|| widgets::table_scroll_height(ui));
    let (report, index, at) = (
        app.inventory.as_ref(),
        app.native_cleanup.index(),
        app.inventory_at,
    );
    build(ui, filter, cols, height)
        .header(30.0, |header| {
            head(header, cols, &mut sort, &rows.rows, &mut selection)
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, rows.rows.len(), |mut row| {
                let Some(line) = rows.rows.get(row.index()) else {
                    return;
                };
                let kind = match (report, index) {
                    (Some(report), Some(index)) => report
                        .node(&line.path)
                        .map(|node| kind_label(node, &index.ctx(report)))
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let mut selected = selection.contains(&line.path);
                row.set_selected(selected);
                let cell = Cell {
                    app_review: &app.review,
                    history: &app.scan_history,
                    at,
                    cols,
                    kind: &kind,
                };
                let (disclosed, clicked, double) = cell.fill(&mut row, line, &mut selected);
                if let Some(key) = toggle_for(line, disclosed, double) {
                    edits.toggle = Some(key);
                }
                if clicked {
                    selected = !selected;
                }
                if selected {
                    selection.insert(line.path.clone());
                } else {
                    selection.remove(&line.path);
                }
                row.response()
                    .context_menu(|ui| row_menu(ui, line, &mut edits));
            });
        });
    if rows.truncated || rows.rows.len() >= ROW_CAP {
        widgets::caption(ui, format!("Showing the {ROW_CAP} largest rows."));
    }
    app.sorts.explorer = sort;
    app.selected_explorer = selection;
    apply(app, edits);
}

/// The table with the columns that fit: Check, Name, Size, then Change, Kind, Safety, Files.
fn build<'a>(
    ui: &'a mut egui::Ui,
    filter: Filter,
    cols: Cols,
    height: f32,
) -> egui_extras::TableBuilder<'a> {
    let mut table = widgets::table(ui, &format!("explorer-grid-{filter:?}"))
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .min_scrolled_height(height.min(80.0))
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(30.0).resizable(false))
        .column(Column::remainder().at_least(220.0).clip(true))
        .column(Column::exact(112.0).clip(true));
    for (on, width) in [
        (cols.change, 96.0),
        (true, cols.kind_width),
        (cols.safety, 150.0),
        (cols.files, 88.0),
    ] {
        if on {
            table = table.column(Column::exact(width).clip(true));
        }
    }
    table
}

fn head(
    mut header: egui_extras::TableRow<'_, '_>,
    cols: Cols,
    sort: &mut Sort,
    lines: &[Line],
    selection: &mut HashSet<PathBuf>,
) {
    header.col(|ui| header_check(ui, lines, selection));
    header.col(|ui| header_cell(ui, sort, Col::Name, "Name"));
    header.col(|ui| right(ui, |ui| header_cell(ui, sort, Col::Size, "Size on disk")));
    if cols.change {
        header.col(|ui| header_cell(ui, sort, Col::Change, "Change"));
    }
    header.col(|ui| header_cell(ui, sort, Col::Status, "Kind"));
    if cols.safety {
        header.col(|ui| {
            ui.strong("Safety");
        });
    }
    if cols.files {
        header.col(|ui| right(ui, |ui| header_cell(ui, sort, Col::Procs, "Files")));
    }
}

/// The arrow, or a double click on the name, opens and closes a folder. Neither scans.
pub(crate) fn toggle_for(line: &Line, disclosed: bool, double: bool) -> Option<String> {
    ((disclosed || double) && line.has_children).then(|| explorer_rows::path_key(&line.path))
}

/// Apply what the table's frame asked for. Opening a folder only changes `expanded`.
pub(crate) fn apply_toggle(app: &mut SweepLoomApp, key: String) {
    if !app.expanded_explorer.remove(&key) {
        app.expanded_explorer.insert(key);
    }
}

fn apply(app: &mut SweepLoomApp, edits: Edits) {
    if let Some(action) = edits.action {
        app.path_action(action);
    }
    if let Some(key) = edits.toggle {
        apply_toggle(app, key);
    }
    if let Some(path) = edits.scan {
        app.scan_root = path;
        app.run_scan();
    }
}

/// The row's context menu: the shared file actions, plus a scan of just this folder.
fn row_menu(ui: &mut egui::Ui, line: &Line, edits: &mut Edits) {
    crate::disk_actions::menu_items(ui, &line.path, &mut edits.action, true);
    if !line.is_file && ui.button("Scan this folder").clicked() {
        edits.scan = Some(line.path.display().to_string());
        ui.close();
    }
}

fn header_check(ui: &mut egui::Ui, lines: &[Line], selection: &mut HashSet<PathBuf>) {
    let mut all = !lines.is_empty() && lines.iter().all(|line| selection.contains(&line.path));
    if widgets::check(ui, &mut all).changed() {
        for line in lines {
            if all {
                selection.insert(line.path.clone());
            } else {
                selection.remove(&line.path);
            }
        }
    }
}
