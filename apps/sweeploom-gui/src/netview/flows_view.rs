//! The Flows view: capability note, table and details pane, laid out for the
//! space it gets. One composition for the Network screen and the Inspector.

use std::sync::Arc;

use eframe::egui::{self, Margin, ScrollArea, Ui};

use super::ModalNet;
use super::ctx::NetCtx;
use super::flow_detail;
use super::flow_rows::{Query, RowSet, rows_for};
use super::flows_table::{self, Opts, TableEvent};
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
        let s = set.summary;
        let none = s.open + s.listening + s.closed == 0;
        let only_listeners = s.listening > 0 && !state.listeners && state.filter.is_empty();
        let text = if none {
            "No connections in this scope in the last 5 min."
        } else if only_listeners && s.open + s.closed == 0 {
            "Only listening sockets here. Turn on Show listeners, or open the Listening tab."
        } else {
            "No flows match the current filter."
        };
        ui.add_space(8.0);
        widgets::caption(ui, text);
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
