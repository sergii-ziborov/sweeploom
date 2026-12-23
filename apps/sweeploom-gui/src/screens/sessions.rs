//! Logical session table. A row opens the Inspector for that session.

use super::session_fills::{self, Clicks};
use super::session_plan;
use super::session_raw;
use super::session_rows::Line;
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::sort::{Col, header_cell, header_cell_with_tip};
use crate::theme;
use crate::widgets;
use eframe::egui::{self, Key, Modifiers};
use egui_extras::Column;

const MEMORY_TIP: &str = "Sum of each process's resident memory. Shared pages are counted in every process, so several simulators can each show the same runtime and the column adds up past the RAM actually in use. The line under a number is the largest process, or how many processes share that sum.";

pub fn ui_sessions(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        crate::edition::full_only(
            ui,
            "Live sessions need the full open-source edition",
            "App Store apps run in the macOS App Sandbox, which hides other apps' processes. This edition shows host memory and CPU on Overview, but it cannot list, group or stop dev servers, agents and builds.",
        );
        return;
    }
    if let Some(snapshot) = &app.snapshot {
        app.node_versions
            .poll(&snapshot.processes, snapshot.captured_at, ui.ctx());
    }
    let rewound = app.rewind.is_rewound();
    session_plan::lock(ui.ctx(), rewound);
    sync_board(app);
    widgets::caption(ui, &app.session_board.caption);
    ui.add_space(theme::MD);
    widgets::toolbar(ui, |ui| {
        if !app.group_raw {
            widgets::search_field(
                ui,
                &mut app.session_search,
                "Filter: tool, Node version, PID or folder",
                300.0,
            );
            if !app.session_search.is_empty() && widgets::button(ui, "Clear", true).clicked() {
                app.session_search.clear();
            }
            ui.end_row();
            ui.add_space(theme::XS);
        }
        session_plan::controls(app, ui);
    });
    session_plan::extras(app, ui);
    if rewound && !app.rewind.is_rewound() {
        // A click went back to live: the board was built for the moment shown.
        ui.ctx().request_repaint();
        return;
    }
    if app.group_raw {
        session_raw::draw(app, ui);
        return;
    }
    draw_session_table(app, ui);
}

fn sync_board(app: &mut SweepLoomApp) {
    let view = super::session_board::BoardView {
        sessions: &app.sessions,
        processes: app
            .snapshot
            .as_ref()
            .map(|item| item.processes.as_slice())
            .unwrap_or(&[]),
        captured_at: app.snapshot.as_ref().map(|item| item.captured_at),
        sampled: app.snapshot.is_some(),
        disk_secs: app.sample_period,
        flows: &app.net.flows,
        gpu: app.vitals.latest().and_then(|now| now.reading.gpu.as_ref()),
        versions: &app.node_versions,
        search: &app.session_search,
        show_all: app.show_all_apps,
        sort: app.sorts.session,
        expanded: &app.expanded_sessions,
    };
    app.session_board.ensure(&view);
}

/// Up / Down / Home / End / PageUp / PageDown move the cursor over session
/// rows; Enter opens the Inspector. Returns the line to scroll to.
fn cursor_keys(
    app: &mut SweepLoomApp,
    ctx: &egui::Context,
    selected: &mut Option<sweeploom_core::SessionId>,
) -> Option<usize> {
    if app.inspect.is_open() || ctx.wants_keyboard_input() {
        return None;
    }
    let rows: Vec<(usize, sweeploom_core::SessionId)> = app
        .session_board
        .lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| match line {
            Line::Session { index, .. } => app.sessions.get(*index).map(|s| (at, s.id)),
            Line::Group(_) => None,
        })
        .collect();
    let last = rows.len().checked_sub(1)?;
    let here = (*selected).and_then(|id| rows.iter().position(|(_, row)| *row == id));
    let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let next = if pressed(Key::ArrowDown) {
        here.map_or(0, |at| (at + 1).min(last))
    } else if pressed(Key::ArrowUp) {
        here.map_or(0, |at| at.saturating_sub(1))
    } else if pressed(Key::PageDown) {
        here.map_or(0, |at| (at + 10).min(last))
    } else if pressed(Key::PageUp) {
        here.map_or(0, |at| at.saturating_sub(10))
    } else if pressed(Key::Home) {
        0
    } else if pressed(Key::End) {
        last
    } else {
        if pressed(Key::Enter)
            && let Some(id) = *selected
        {
            app.inspect
                .open(Subject::Session(id), InspectTab::Overview, None);
        }
        return None;
    };
    *selected = Some(rows[next].1);
    Some(rows[next].0)
}

/// The selected session did not run at the moment shown: a ghost row above the table.
fn ghost(app: &mut SweepLoomApp, ui: &mut egui::Ui, id: sweeploom_core::SessionId) {
    let name = crate::rewind::live_session(app, id)
        .map_or_else(|| "session".to_owned(), |live| live.label().to_owned());
    let subject = sweeploom_rewind::Subject::Session(id);
    if let Some(crate::rewind::GhostAct::Jump(at)) =
        crate::rewind::ghost_row(ui, app, &subject, &name)
    {
        crate::rewind::seek(app, at);
    }
}

fn draw_session_table(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut sort = app.sorts.session;
    let before = app.selected_session;
    let mut selected = before;
    let absent = selected.is_some_and(|id| {
        !app.session_board.rows.iter().any(|row| {
            app.sessions
                .get(row.index)
                .is_some_and(|session| session.id == id)
        })
    });
    if absent && app.rewind.is_rewound() {
        // The selection survives scrubbing: say what it was at this moment.
        if let Some(id) = selected {
            ghost(app, ui, id);
        }
    } else if absent {
        selected = None;
    }
    let jump = cursor_keys(app, ui.ctx(), &mut selected);
    let mut planned = std::mem::take(&mut app.planned_keys);
    let mut clicks = Clicks::default();
    let row_count = app.session_board.lines.len();
    // Resource columns need room for both directions; below that they shrink and clip.
    let narrow = ui.available_width() < 1_200.0;
    let pick = |wide: f32, tight: f32| if narrow { tight } else { wide };
    widgets::fit::trailing(ui, 0.0, |ui, height| {
        // TableBuilder paints resize guides using the containing UI's bottom.
        // Keep both their paint and hit area inside the reserved table region.
        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
        let mut table = crate::widgets::table(ui, "sessions-workloads-v4")
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .min_scrolled_height(height)
            .max_scroll_height(height)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(34.0).clip(true).resizable(false))
            .column(Column::remainder().at_least(pick(220.0, 110.0)).clip(true))
            .column(Column::exact(pick(104.0, 76.0)).clip(true))
            .column(Column::exact(pick(132.0, 100.0)).clip(true))
            .column(Column::exact(pick(72.0, 52.0)).clip(true))
            .column(Column::exact(pick(142.0, 112.0)).clip(true))
            .column(Column::exact(pick(142.0, 112.0)).clip(true))
            .column(Column::exact(pick(58.0, 46.0)).clip(true))
            .column(Column::exact(pick(168.0, 108.0)).clip(true))
            .column(
                Column::initial(240.0)
                    .at_least(pick(120.0, 40.0))
                    .clip(true),
            );
        if let Some(line) = jump {
            table = table.scroll_to_row(line, None);
        }
        let scrolled = table
            .header(30.0, |mut header| {
                header.col(|ui| {
                    ui.strong("");
                });
                header.col(|ui| header_cell(ui, &mut sort, Col::Name, "Session"));
                header.col(|ui| header_cell(ui, &mut sort, Col::Procs, "Processes"));
                header.col(|ui| {
                    header_cell_with_tip(ui, &mut sort, Col::Size, "Memory", MEMORY_TIP);
                });
                header.col(|ui| header_cell(ui, &mut sort, Col::Cpu, "CPU"));
                header.col(|ui| {
                    ui.strong("Disk ↓ ↑")
                        .on_hover_text("Current read / write bytes per second");
                });
                header.col(|ui| {
                    ui.strong("Network ↓ ↑")
                        .on_hover_text("Current received / sent bytes per second");
                });
                header.col(|ui| {
                    ui.strong("GPU").on_hover_text("Current GPU utilisation");
                });
                header.col(|ui| header_cell(ui, &mut sort, Col::Status, "Status"));
                header.col(|ui| {
                    ui.strong("Project / cwd");
                });
            })
            .body(|body| {
                body.rows(widgets::TABLE_ROW_TALL, row_count, |mut row| {
                    session_fills::fill_line(
                        &app.session_board.lines,
                        &app.sessions,
                        &app.session_board.rows,
                        &mut planned,
                        &mut row,
                        &mut selected,
                        &mut clicks,
                    );
                });
            });
        crate::file_icon::note_motion(ui, scrolled.state.offset, scrolled.state.velocity());
    });
    app.planned_keys = planned;
    app.sorts.session = sort;
    if let Some(key) = clicks.toggle
        && !app.expanded_sessions.remove(&key)
    {
        app.expanded_sessions.insert(key);
    }
    if before != selected {
        app.helper_keys.clear();
        app.confirm_helpers = false;
    }
    app.selected_session = selected;
    if let Some((id, focus)) = clicks.open {
        app.inspect
            .open(Subject::Session(id), InspectTab::Overview, Some(focus));
    }
}
