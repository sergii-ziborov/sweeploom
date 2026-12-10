//! The Flows view: capability note, table and details pane, laid out for the
//! space it gets. One composition for the Network screen and the Inspector.

use std::sync::Arc;

use eframe::egui::{self, Margin, ScrollArea, Ui};

use super::ModalNet;
use super::ctx::NetCtx;
use super::flow_detail;
use super::flow_rows::{Query, RowSet, rows_for};
use super::flows_table::{self, Opts, TableEvent};
use super::node_text::plural;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;
use crate::widgets::{self, fit};

/// Body width from which the details dock to the right.
const DOCK_WIDTH: f32 = 1000.0;

/// Where the view lives.
pub(crate) struct Place {
    /// Table id: `flows-screen` or `flows-modal`.
    pub table: &'static str,
    /// Side panel id.
    pub panel: &'static str,
    /// Wide layout panel width.
    pub panel_width: f32,
    /// Show the Process column and the process link.
    pub with_process: bool,
    /// Table keys are active.
    pub keys: bool,
    /// Enter and double-click open the Inspector.
    pub enter_opens: bool,
}

/// Rows for the current filter, toggles and sort.
pub(crate) fn rows(ui: &Ui, ctx: &NetCtx, state: &ModalNet, place: &Place) -> Arc<RowSet> {
    let query = Query {
        filter: state.filter.clone(),
        loopback: state.loopback,
        closed: state.closed,
        listeners: state.listeners,
        sort: state.sort,
    };
    let id = ui.id().with(("flow-rows", place.table));
    rows_for(ui, id, ctx, &query, state.paused)
}

fn capability_note(ui: &mut Ui) {
    let text = if cfg!(windows) {
        "Per-connection bytes need SweepLoom to run as administrator. Weights show connection counts."
    } else {
        "This OS does not give SweepLoom bytes per connection yet. Weights show connection counts."
    };
    ui.horizontal(|ui| {
        icons::show(ui, Glyph::Tab(TabGlyph::Info), 13.0, theme::muted(ui));
        widgets::caption(ui, text);
    });
}

/// Why the table is empty. A filter that only listening sockets match says so,
/// and points at the toggle (and at the Listening tab where the screen has one).
fn empty_text(set: &RowSet, place: &Place) -> String {
    let s = set.summary;
    if s.open + s.listening + s.closed == 0 {
        return "No connections in this scope in the last 5 min.".to_owned();
    }
    if set.hidden_listeners == 0 {
        return "No flows match the current filter.".to_owned();
    }
    let sockets = plural(
        set.hidden_listeners,
        "listening socket",
        "listening sockets",
    );
    let verb = if set.hidden_listeners == 1 {
        "matches"
    } else {
        "match"
    };
    let tab = if place.table == "flows-modal" {
        ""
    } else {
        ", or open the Listening tab"
    };
    format!("{sockets} {verb}. Turn on Show listeners{tab}.")
}

/// Draw note, table and details.
pub(crate) fn show(
    ui: &mut Ui,
    ctx: &NetCtx,
    state: &mut ModalNet,
    set: &RowSet,
    place: &Place,
) -> Option<TableEvent> {
    if ctx.history.now().is_none() {
        widgets::caption(ui, "Waiting for the first network sample\u{2026}");
        return None;
    }
    if !ctx.history.bytes_available() {
        capability_note(ui);
    }
    if set.rows.is_empty() {
        ui.add_space(8.0);
        widgets::caption(ui, empty_text(set, place));
        return None;
    }
    // The table is the last block of the page: it takes what is left.
    fit::trailing(ui, 0.0, |ui, _| {
        if ui.available_width() >= DOCK_WIDTH {
            docked(ui, ctx, state, set, place)
        } else {
            stacked(ui, ctx, state, set, place)
        }
    })
}

fn table_opts(place: &Place, height: f32) -> Opts {
    Opts {
        id: place.table,
        with_process: place.with_process,
        keys: place.keys,
        enter_opens: place.enter_opens,
        height,
    }
}

fn docked(
    ui: &mut Ui,
    ctx: &NetCtx,
    state: &mut ModalNet,
    set: &RowSet,
    place: &Place,
) -> Option<TableEvent> {
    let mut event = None;
    let frame = egui::Frame::NONE.inner_margin(Margin {
        left: 12,
        right: 0,
        top: 0,
        bottom: 0,
    });
    let selected = state.selected;
    egui::SidePanel::right(place.panel)
        .resizable(true)
        .default_width(place.panel_width)
        .width_range(280.0..=460.0)
        .frame(frame)
        .show_inside(ui, |ui| {
            ScrollArea::vertical()
                .id_salt((place.panel, "scroll"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    event = flow_detail::draw(ui, ctx, selected.as_ref(), place);
                });
        });
    let height = ui.available_height();
    let opts = table_opts(place, height);
    let table = flows_table::draw(ui, ctx, set, &mut state.selected, &mut state.sort, &opts);
    table.or(event)
}

fn stacked(
    ui: &mut Ui,
    ctx: &NetCtx,
    state: &mut ModalNet,
    set: &RowSet,
    place: &Place,
) -> Option<TableEvent> {
    let total = ui.available_height();
    let table_h = (total * 0.55).max(120.0).min(total);
    let opts = table_opts(place, table_h);
    let mut event = flows_table::draw(ui, ctx, set, &mut state.selected, &mut state.sort, &opts);
    ui.add_space(8.0);
    let detail_h = (ui.available_height()).max(60.0);
    ScrollArea::vertical()
        .id_salt((place.panel, "scroll-below"))
        .max_height(detail_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let found = flow_detail::draw(ui, ctx, state.selected.as_ref(), place);
            event = event.or(found);
        });
    event
}

#[cfg(test)]
mod tests {
    use super::super::flow_rows::Summary;
    use super::*;

    fn place(table: &'static str) -> Place {
        Place {
            table,
            panel: "panel",
            panel_width: 300.0,
            with_process: true,
            keys: true,
            enter_opens: true,
        }
    }

    fn empty(open: usize, listening: usize, hidden: usize) -> RowSet {
        RowSet {
            rows: Vec::new(),
            summary: Summary {
                open,
                listening,
                closed: 0,
            },
            hidden_listeners: hidden,
        }
    }

    #[test]
    fn the_empty_text_tells_a_hidden_listener_from_a_missing_match() {
        let screen = place("flows-screen");
        assert!(empty_text(&empty(0, 0, 0), &screen).starts_with("No connections"));
        assert!(empty_text(&empty(3, 0, 0), &screen).starts_with("No flows match"));
        let found = empty_text(&empty(0, 2, 2), &screen);
        assert!(found.starts_with("2 listening sockets match"), "{found}");
        assert!(found.contains("Show listeners") && found.contains("Listening tab"));
        // Only a filter that listeners match counts, whatever else is open.
        assert!(empty_text(&empty(5, 2, 1), &screen).starts_with("1 listening socket matches"));
    }

    #[test]
    fn the_inspector_has_no_listening_tab_to_point_at() {
        let found = empty_text(&empty(0, 1, 1), &place("flows-modal"));
        assert!(found.contains("Show listeners"), "{found}");
        assert!(!found.contains("Listening tab"), "{found}");
    }
}
