//! Observed process history. Never invented from before SweepLoom started.

use sweeploom_core::ProcessKey;

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::inspect::{InspectTab, Subject};
use crate::sort::{Col, Sort, header_cell};
use crate::top_tabs::{Badge, BadgeKind, TabKey, TopTab};
use eframe::egui;
use egui_extras::Column;

use super::history_rows::Line;

#[path = "history_cells.rs"]
mod cells;

/// History sub-view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HistoryView {
    /// Observed process CPU/RAM.
    #[default]
    Activity,
    /// Saved Explorer scans and folder measurements.
    DiskScans,
}

pub fn ui_history(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        crate::edition::full_only_note(
            ui,
            "Process activity history needs process access the App Sandbox does not give.",
        );
        ui.add_space(crate::theme::SM);
        crate::disk_history::ui(app, ui);
        return;
    }
    match app.history_view {
        HistoryView::Activity => activity(app, ui),
        HistoryView::DiskScans => crate::disk_history::ui(app, ui),
    }
}

/// Header tabs: process activity and saved disk scans.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let mut activity = TopTab::plain(
        TabKey::History(HistoryView::Activity),
        Glyph::Tab(TabGlyph::Pulse),
        "Activity",
        "Process activity",
    );
    activity.tip = format!("Process activity. {}", hint_for(HistoryView::Activity));
    let mut scans = TopTab::plain(
        TabKey::History(HistoryView::DiskScans),
        Glyph::Tab(TabGlyph::ScanStack),
        "Disk scans",
        "Disk scans",
    );
    scans.tip = format!("Disk scans. {}", hint_for(HistoryView::DiskScans));
    let count = app.scan_history.scans().len();
    scans.badge = (count > 0).then(|| Badge {
        text: count.to_string(),
        kind: BadgeKind::Count,
    });
    (vec![activity, scans], TabKey::History(app.history_view))
}

/// Switch the History view.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: HistoryView) {
    app.history_view = view;
}

fn hint_for(view: HistoryView) -> &'static str {
    match view {
        HistoryView::Activity => {
            "Process CPU and memory observed since SweepLoom started. Groups start collapsed; click a member to inspect it."
        }
        HistoryView::DiskScans => {
            "Saved Explorer scans and folder measurements survive restarts. Nothing is invented for time before history was enabled."
        }
    }
}

fn activity(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.snapshot.is_none() {
        ui.label("No live snapshot yet.");
        return;
    }
    sync_board(app);
    let mut sort = app.sorts.history;
    let mut open = None;
    let mut toggle = None;
    draw_table(
        ui,
        &app.history_board.lines,
        &mut sort,
        &mut open,
        &mut toggle,
    );
    app.sorts.history = sort;
    if let Some(key) = toggle
        && !app.expanded_history.remove(&key)
    {
        app.expanded_history.insert(key);
    }
    if let Some((key, focus)) = open {
        app.inspect
            .open(Subject::Process(key), InspectTab::Overview, Some(focus));
    }
}

fn sync_board(app: &mut SweepLoomApp) {
    // The board leaves the app while it builds, so the tails can borrow the app.
    let mut board = std::mem::take(&mut app.history_board);
    if let Some(snapshot) = app.snapshot.as_ref() {
        // Rewound with a moment on screen: rows come from the timeline's tails.
        let from_tail = app.rewind.is_rewound() && crate::rewind::tail(app).is_some();
        let tails = |key: ProcessKey| crate::rewind::proc_tail(app, key);
        let view = super::history_board::View {
            captured: snapshot.captured_at,
            processes: snapshot.processes.as_slice(),
            history: &app.history,
            sessions: &app.sessions,
            sort: app.sorts.history,
            expanded: &app.expanded_history,
            tails: from_tail.then_some(&tails as super::history_board::Tails<'_>),
        };
        board.ensure(&view);
    }
    app.history_board = board;
}

fn draw_table(
    ui: &mut egui::Ui,
    lines: &[Line],
    sort: &mut Sort,
    open: &mut Option<(ProcessKey, egui::Id)>,
    toggle: &mut Option<String>,
) {
    crate::widgets::fit::trailing(ui, 0.0, |ui, height| {
        table(ui, lines, sort, open, toggle, height)
    });
}

fn table(
    ui: &mut egui::Ui,
    lines: &[Line],
    sort: &mut Sort,
    open: &mut Option<(ProcessKey, egui::Id)>,
    toggle: &mut Option<String>,
    height: f32,
) {
    let count = lines.len();
    let scrolled = crate::widgets::table(ui, "history-grid")
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(200.0).clip(true))
        .column(Column::exact(88.0).clip(true))
        .column(Column::exact(88.0).clip(true))
        .column(Column::exact(72.0).clip(true))
        .column(Column::exact(76.0).clip(true))
        .column(Column::exact(140.0).clip(true))
        .column(Column::exact(76.0).clip(true))
        .header(30.0, |mut header| {
            header.col(|ui| header_cell(ui, sort, Col::Name, "Process"));
            header.col(|ui| header_cell(ui, sort, Col::Size, "RSS"));
            header.col(|ui| header_cell(ui, sort, Col::Procs, "Peak"));
            header.col(|ui| header_cell(ui, sort, Col::Cpu, "CPU"));
            header.col(|ui| {
                ui.strong("5m avg");
            });
            header.col(|ui| {
                ui.strong("CPU trend");
            });
            header.col(|ui| header_cell(ui, sort, Col::Status, "Samples"));
        })
        .body(|body| {
            body.rows(crate::widgets::TABLE_ROW, count, |mut row| {
                match lines.get(row.index()) {
                    Some(line @ Line::Group { key, .. }) => {
                        cells::fill_group(&mut row, line, toggle);
                        if row.response().clicked() {
                            *toggle = Some(key.clone());
                        }
                    }
                    Some(Line::Item(item)) => cells::fill_item(&mut row, item, open),
                    None => {}
                }
            });
        });
    crate::file_icon::note_motion(ui, scrolled.state.offset, scrolled.state.velocity());
}
