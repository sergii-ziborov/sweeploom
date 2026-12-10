//! The Wireshark-style flows table. One widget for the Network screen and the
//! Inspector, with or without the Process column.

use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText, Sense, Ui};
use egui_extras::Column;
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::flow_history::FlowKey;
use super::flow_rows::{FlowCol, FlowRow, FlowSort, RowSet};
use super::flows_cells::{Env, RowOut, paint_row};
use super::flows_cols::{self, HOST_MIN};
use crate::icons::{self, Glyph};
use crate::theme;
use crate::widgets;

/// Height of a body row.
pub(crate) const ROW_H: f32 = 26.0;
/// Height of the header row.
pub(crate) const HEADER_H: f32 = 26.0;

/// How one table is drawn.
pub(crate) struct Opts {
    /// Unique table id (`flows-screen`, `flows-modal`).
    pub id: &'static str,
    /// Show the Process column.
    pub with_process: bool,
    /// Arrow keys, PageUp/Down, Home and End move the cursor.
    pub keys: bool,
    /// Enter and double-click report `Open`.
    pub enter_opens: bool,
    /// Height of header plus body.
    pub height: f32,
}

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableEvent {
    /// Open this flow in the Inspector.
    Open(FlowKey),
    /// Open this process.
    Process(ProcessKey),
    /// Open this Watch alert.
    Alert(crate::watch::AlertId),
}

/// Draw the table. Selection and sorting are written back through the
/// references; `Open` and `Process` are returned.
pub(crate) fn draw(
    ui: &mut Ui,
    ctx: &NetCtx,
    set: &RowSet,
    selected: &mut Option<FlowKey>,
    sort: &mut FlowSort,
    opts: &Opts,
) -> Option<TableEvent> {
    let cols = flows_cols::pick(
        ui.available_width(),
        opts.with_process,
        ctx.history.bytes_available(),
    );
    let slots = cols.slots();
    let mut event = None;
    let mut scroll_to = None;
    if opts.keys && !ui.ctx().wants_keyboard_input() {
        let (moved, enter) = keyboard(ui, set, selected);
        scroll_to = moved;
        if enter && opts.enter_opens {
            event = selected.map(TableEvent::Open);
        }
    }
    let scroll_to = follow_selection(ui, opts.id, set, selected, scroll_to);
    let env = env_of(ctx, cols.merge_io, opts);
    let hover_id = ui.id().with((opts.id, "hover-row"));
    let before: Option<usize> = ui.data(|data| data.get_temp(hover_id)).flatten();
    let mut hover_now = None;
    let body_h = (opts.height - HEADER_H - 4.0).max(ROW_H * 2.0);
    let host_min = host_min(ui.available_width(), &slots);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let stale = columns_changed(ui, opts.id, &slots);
        let mut table = widgets::table(ui, opts.id)
            .striped(false)
            .resizable(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body_h)
            .max_scroll_height(body_h)
            // Oldest first puts the newest at the bottom; follow it there.
            .stick_to_bottom(sort.col == FlowCol::First && !sort.desc);
        if stale {
            table.reset();
        }
        for slot in &slots {
            table = table.column(match slot.width {
                Some(width) => Column::exact(width).clip(true),
                None => Column::remainder().at_least(host_min).clip(true),
            });
        }
        if let Some(row) = scroll_to {
            table = table.scroll_to_row(row, None);
        }
        table
            .header(HEADER_H, |mut header| {
                for slot in &slots {
                    header.col(|ui| header_cell(ui, slot.col, cols.merge_io, sort));
                }
            })
            .body(|body| {
                body.rows(ROW_H, set.rows.len(), |mut trow| {
                    let index = trow.index();
                    let Some(row) = set.rows.get(index) else {
                        return;
                    };
                    let is_selected = *selected == Some(row.key);
                    let out = paint_row(
                        &mut trow,
                        &slots,
                        row,
                        is_selected,
                        before == Some(index),
                        &env,
                    );
                    #[cfg(test)]
                    super::flows_probe::record(
                        trow.response().ctx.clone(),
                        opts.id,
                        row.key,
                        &out.cells,
                    );
                    if out.hovered {
                        hover_now = Some(index);
                    }
                    event = row_event(&out, row, selected, opts).or(event);
                });
            });
    });
    ui.data_mut(|data| data.insert_temp(hover_id, hover_now));
    event
}

/// What the cells of one frame share.
fn env_of<'a>(ctx: &'a NetCtx<'a>, merged: bool, opts: &Opts) -> Env<'a> {
    let now = std::time::SystemTime::now();
    Env {
        now,
        sample: ctx.history.now().unwrap_or(now),
        link_tip: if opts.enter_opens {
            "Open in Inspector"
        } else {
            "Show only this process"
        },
        started: ctx.history.started(),
        merged,
        ctx,
    }
}

/// What a row's clicks ask for. A single click selects (written to selected);
/// only a double-click on the row, the process link or a Watch marker opens something.
fn row_event(
    out: &RowOut,
    row: &FlowRow,
    selected: &mut Option<FlowKey>,
    opts: &Opts,
) -> Option<TableEvent> {
    if let Some(id) = out.alert {
        return Some(TableEvent::Alert(id));
    }
    if out.process {
        return Some(TableEvent::Process(row.owner));
    }
    if !out.clicked {
        return None;
    }
    *selected = Some(row.key);
    (out.double && opts.enter_opens).then_some(TableEvent::Open(row.key))
}

/// Least width of the Host column: what the fixed columns leave, within 60..=HOST_MIN.
fn host_min(width: f32, slots: &[flows_cols::Slot]) -> f32 {
    let fixed: f32 = slots.iter().filter_map(|slot| slot.width).sum();
    (width - fixed).clamp(60.0, HOST_MIN)
}

/// egui_extras keeps column widths by position and only resets when the column
/// count changes; a different set with the same count would reuse another
/// column's width and push the table past its pane.
fn columns_changed(ui: &Ui, id: &str, slots: &[flows_cols::Slot]) -> bool {
    let sig_id = ui.id().with((id, "slot-sig"));
    let sig: u64 = slots
        .iter()
        .fold(0, |acc, slot| acc * 31 + slot.col as u64 + 1);
    let stale = ui.data(|data| data.get_temp::<u64>(sig_id)) != Some(sig);
    ui.data_mut(|data| data.insert_temp(sig_id, sig));
    stale
}

fn header_cell(ui: &mut Ui, col: FlowCol, merged: bool, sort: &mut FlowSort) {
    ui.add_space(8.0);
    let active = sort.col == col;
    let color = if active {
        theme::accent()
    } else {
        ui.visuals().strong_text_color()
    };
    let label = RichText::new(flows_cols::title(col, merged))
        .strong()
        .color(color);
    let response = ui.add(
        egui::Label::new(label)
            .selectable(false)
            .sense(Sense::click()),
    );
    if active {
        ui.add_space(4.0);
        let glyph = if sort.desc {
            Glyph::SortDesc
        } else {
            Glyph::SortAsc
        };
        icons::show(ui, glyph, 12.0, color);
    }
    if widgets::pointer(response).clicked() {
        if active {
            sort.desc = !sort.desc;
        } else {
            // Last active starts with the newest.
            *sort = FlowSort {
                col,
                desc: col == FlowCol::Last,
            };
        }
    }
}

/// A selection set from outside (a shot, a link) scrolls its row into view; the
/// table otherwise sticks to the bottom and would hide it.
fn follow_selection(
    ui: &mut Ui,
    id: &str,
    set: &RowSet,
    selected: &Option<FlowKey>,
    scroll_to: Option<usize>,
) -> Option<usize> {
    let seen_id = ui.id().with((id, "seen-selected"));
    let seen: Option<FlowKey> = ui.data(|data| data.get_temp(seen_id)).flatten();
    ui.data_mut(|data| data.insert_temp(seen_id, *selected));
    if scroll_to.is_none() && *selected != seen {
        return selected.as_ref().and_then(|key| set.position(key));
    }
    scroll_to
}

/// Move the cursor. Returns the row to scroll to and whether Enter was pressed.
fn keyboard(ui: &mut Ui, set: &RowSet, selected: &mut Option<FlowKey>) -> (Option<usize>, bool) {
    let last = set.rows.len().checked_sub(1);
    let Some(last) = last else {
        return (None, false);
    };
    let page = 8_usize;
    let at = selected.as_ref().and_then(|key| set.position(key));
    let pressed = |key: Key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let target = if pressed(Key::ArrowDown) {
        Some(at.map_or(0, |at| (at + 1).min(last)))
    } else if pressed(Key::ArrowUp) {
        Some(at.map_or(last, |at| at.saturating_sub(1)))
    } else if pressed(Key::PageDown) {
        Some(at.map_or(0, |at| (at + page).min(last)))
    } else if pressed(Key::PageUp) {
        Some(at.map_or(0, |at| at.saturating_sub(page)))
    } else if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else {
        None
    };
    let enter = pressed(Key::Enter);
    if let Some(row) = target {
        *selected = set.rows.get(row).map(|row| row.key);
    }
    (target, enter && selected.is_some())
}
