//! Network screen, Listening tab: sockets waiting for connections.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText, Sense, Ui};
use egui_extras::Column;
use sweeploom_core::{NetProto, ProcessKey};

use super::ctx::NetCtx;
use super::flow_history::FlowKey;
use super::service_names;
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::widgets::{self, fit};

#[derive(Clone, Debug)]
struct Row {
    key: FlowKey,
    process: String,
    /// The same with the full name, for the hover.
    full: String,
    port: u16,
    bind: String,
    connections: usize,
}

#[derive(Clone)]
struct Cached {
    epoch: u32,
    rows: Arc<Vec<Row>>,
}

fn bind_label(ip: IpAddr) -> String {
    if ip.is_unspecified() {
        format!("all interfaces ({ip})")
    } else if ip.is_loopback() {
        format!("this computer only ({ip})")
    } else {
        ip.to_string()
    }
}

fn build(ctx: &NetCtx) -> Vec<Row> {
    let mut inbound: HashMap<(ProcessKey, u16), usize> = HashMap::new();
    for record in ctx
        .records()
        .filter(|r| r.inbound && !r.is_closed() && r.key.remote.is_some())
    {
        *inbound
            .entry((record.key.owner, record.key.local.port()))
            .or_default() += 1;
    }
    let mut rows: Vec<Row> = ctx
        .records()
        .filter(|record| record.is_listener() && !record.is_closed())
        .map(|record| {
            let hosted = service_names::hosted(&record.process, record.pid);
            let mut full = format!("{} \u{00b7} pid {}", record.process, record.pid);
            if let Some(list) = service_names::listing(&hosted) {
                full.push_str(&format!("\n{list}"));
            }
            (record, hosted, full)
        })
        .map(|(record, hosted, full)| Row {
            key: record.key,
            process: format!(
                "{} {}",
                service_names::display(&record.process, &hosted),
                record.pid
            ),
            full,
            port: record.key.local.port(),
            bind: bind_label(record.key.local.ip()),
            connections: inbound
                .get(&(record.key.owner, record.key.local.port()))
                .copied()
                .unwrap_or(0),
        })
        .collect();
    rows.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.process.cmp(&b.process)));
    rows
}

fn rows(ui: &Ui, ctx: &NetCtx) -> Arc<Vec<Row>> {
    let slot = ui.id().with("listening-rows");
    if let Some(hit) = ui.data(|data| data.get_temp::<Cached>(slot))
        && hit.epoch == ctx.history.epoch
    {
        return hit.rows;
    }
    let fresh = Arc::new(build(ctx));
    ui.data_mut(|data| {
        data.insert_temp(
            slot,
            Cached {
                epoch: ctx.history.epoch,
                rows: Arc::clone(&fresh),
            },
        );
    });
    fresh
}

/// Draw the tab. A click or Enter opens the process on its Network tab,
/// filtered to the port, with listeners shown so that the row is there.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    let cursor_id = ui.id().with("listening-cursor");
    let mut cursor: Option<FlowKey> = ui
        .data(|data| data.get_temp::<Option<FlowKey>>(cursor_id))
        .flatten();
    let mut open: Option<(ProcessKey, u16)> = None;
    {
        let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None);
        if ctx.history.now().is_none() {
            widgets::caption(ui, "Waiting for the first network sample\u{2026}");
            return;
        }
        let list = rows(ui, &ctx);
        widgets::caption(
            ui,
            "Sockets waiting for connections. Click a row to open its process on that port.",
        );
        if list.is_empty() {
            ui.add_space(8.0);
            widgets::caption(ui, "No listening sockets in the latest sample.");
            return;
        }
        let scroll_to = if app.inspect.is_open() || ui.ctx().wants_keyboard_input() {
            None
        } else {
            keyboard(ui, &list, &mut cursor, &mut open)
        };
        // The table is the last block of the page: it takes what is left.
        fit::trailing(ui, 0.0, |ui, body| {
            table(ui, &ctx, &list, &mut cursor, &mut open, scroll_to, body);
        });
    }
    ui.data_mut(|data| data.insert_temp(cursor_id, cursor));
    if let Some((owner, port)) = open {
        app.inspect
            .open_filtered(Subject::Process(owner), format!("port:{port}"), None);
    }
}

fn keyboard(
    ui: &Ui,
    list: &[Row],
    cursor: &mut Option<FlowKey>,
    open: &mut Option<(ProcessKey, u16)>,
) -> Option<usize> {
    let last = list.len().checked_sub(1)?;
    let at = cursor.and_then(|key| list.iter().position(|row| row.key == key));
    let pressed = |key: Key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let target = if pressed(Key::ArrowDown) {
        Some(at.map_or(0, |at| (at + 1).min(last)))
    } else if pressed(Key::ArrowUp) {
        Some(at.map_or(last, |at| at.saturating_sub(1)))
    } else if pressed(Key::PageDown) {
        Some(at.map_or(0, |at| (at + 8).min(last)))
    } else if pressed(Key::PageUp) {
        Some(at.map_or(0, |at| at.saturating_sub(8)))
    } else if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else {
        None
    };
    if let Some(row) = target {
        *cursor = Some(list[row].key);
    }
    if pressed(Key::Enter)
        && let Some(row) = cursor.and_then(|key| list.iter().find(|row| row.key == key))
    {
        *open = Some((row.key.owner, row.port));
    }
    target
}

fn table(
    ui: &mut Ui,
    ctx: &NetCtx,
    list: &[Row],
    cursor: &mut Option<FlowKey>,
    open: &mut Option<(ProcessKey, u16)>,
    scroll_to: Option<usize>,
    height: f32,
) {
    // At 620 points the remainder column keeps about 180.
    let (bound, last) = if ui.available_width() >= 800.0 {
        (250.0, 120.0)
    } else {
        (170.0, 110.0)
    };
    let mut builder = widgets::table(ui, "listening-grid")
        .striped(true)
        .resizable(false)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .column(Column::exact(80.0))
        .column(Column::exact(72.0))
        .column(Column::initial(bound).at_least(150.0).clip(true))
        .column(Column::remainder().at_least(150.0).clip(true))
        .column(Column::exact(last));
    if let Some(row) = scroll_to {
        builder = builder.scroll_to_row(row, None);
    }
    builder
        .header(28.0, |mut header| {
            for name in ["Port", "Proto", "Bound to", "Process", "Connections"] {
                header.col(|ui| {
                    ui.add(egui::Label::new(RichText::new(name).strong()).selectable(false));
                });
            }
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, list.len(), |mut trow| {
                let Some(row) = list.get(trow.index()) else {
                    return;
                };
                trow.set_selected(*cursor == Some(row.key));
                trow.col(|ui| {
                    ui.label(RichText::new(row.port.to_string()).monospace());
                });
                trow.col(|ui| {
                    ui.label(if row.key.proto == NetProto::Tcp {
                        "TCP"
                    } else {
                        "UDP"
                    });
                });
                trow.col(|ui| {
                    ui.add(egui::Label::new(&row.bind).truncate().selectable(false));
                });
                trow.col(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let icon = ctx.icon(row.key.owner);
                    crate::brand::show_marked(ui, &row.process, None, icon.as_deref(), 16.0);
                    ui.add(egui::Label::new(&row.process).truncate().selectable(false))
                        .on_hover_text(&row.full);
                });
                trow.col(|ui| {
                    ui.label(row.connections.to_string());
                });
                if trow.response().clicked() {
                    *cursor = Some(row.key);
                    *open = Some((row.key.owner, row.port));
                }
            });
        });
}
