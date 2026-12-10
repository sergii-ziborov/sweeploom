//! The node modal's Connections tab: a caption and a table, newest first.

use eframe::egui::{self, Align, Id, Layout, RichText, Sense, Ui, vec2};
use egui_extras::Column;

use super::flow_tint;
use super::fmt;
use super::node::{NodeAction, NodeRef};
use super::node_modal::View;
use crate::theme::{self, Tone};
use crate::widgets::{self, fit};

const ROW_H: f32 = 26.0;
/// Connections of the node, newest first.
pub(super) fn connections(ui: &mut Ui, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let facts = &view.cooked.facts;
    let secs = view.cadence.as_secs();
    let mut text = format!(
        "{} seen in the last 5 min. Connections shorter than the sample interval ({secs} s) are usually missed.",
        if facts.seen() == 1 {
            "1 connection".to_owned()
        } else {
            format!("{} connections", facts.seen())
        },
    );
    let counted = view.net.history.bytes_available();
    if !counted {
        text.push_str(" Traffic sizes need admin rights.");
    }
    widgets::caption(ui, text);
    ui.add_space(theme::SM);
    if facts.flows.is_empty() {
        widgets::caption(ui, "No connections in the window.");
        return;
    }
    // Rows of one app show where they go; rows of one destination, who went.
    let by_app = matches!(
        view.open.node,
        NodeRef::App { .. } | NodeRef::Link { dest: None, .. }
    );
    let selected_id = Id::new(("node-flow-selected", view.open.serial));
    let mut selected = ui.data(|data| data.get_temp::<crate::netview::FlowKey>(selected_id));
    fit::trailing(ui, 0.0, |ui, body| {
        let mut table = widgets::table(ui, &format!("node-conn-{}", view.open.serial))
            .striped(true)
            .resizable(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .column(Column::exact(22.0))
            .column(Column::initial(130.0).at_least(80.0).clip(true))
            .column(Column::exact(72.0))
            .column(Column::remainder().at_least(110.0).clip(true))
            .column(Column::exact(58.0));
        if counted {
            table = table.column(Column::exact(72.0));
        }
        table
            .header(ROW_H, |mut header| {
                let first = if by_app { "Remote" } else { "Process" };
                let mut titles = vec!["", first, "Service", "Address", "Age"];
                if counted {
                    titles.push("Traffic");
                }
                for title in titles {
                    header.col(|ui| {
                        ui.label(RichText::new(title).strong());
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_H, facts.flows.len(), |mut row| {
                    let key = facts.flows[row.index()];
                    let Some(record) = view.net.history.get(&key) else {
                        return;
                    };
                    row.set_selected(selected == Some(key));
                    conn_cells(&mut row, view, record, by_app, counted);
                    let response = row.response();
                    if response.clicked() {
                        selected = Some(key);
                    }
                    if response.double_clicked() {
                        actions.push(NodeAction::Flow(key));
                    }
                });
            });
    });
    ui.data_mut(|data| match selected {
        Some(key) => data.insert_temp(selected_id, key),
        None => data.remove::<crate::netview::FlowKey>(selected_id),
    });
}

fn conn_cells(
    row: &mut egui_extras::TableRow<'_, '_>,
    view: &View<'_>,
    record: &super::flow_record::FlowRecord,
    by_app: bool,
    counted: bool,
) {
    let closed = record.is_closed();
    let now = view.net.history.now().unwrap_or(record.last_seen);
    row.col(|ui| {
        let tone = if closed {
            Tone::Muted
        } else {
            flow_tint::state_tone(record.state, 0)
        };
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 4.0, theme::tone(ui, tone));
    });
    row.col(|ui| {
        let ink = flow_tint::ink(ui, closed);
        let text = if by_app {
            if record.host.is_empty() {
                record
                    .key
                    .remote
                    .map_or_else(String::new, |a| a.ip().to_string())
            } else {
                record.host.clone()
            }
        } else {
            format!("{} {}", record.process, record.pid)
        };
        ui.add(
            egui::Label::new(RichText::new(text).color(ink))
                .truncate()
                .selectable(false),
        );
    });
    row.col(|ui| {
        let ink = flow_tint::ink(ui, closed);
        let port = super::domain::service_port(
            &record.key.local,
            record.key.remote.as_ref(),
            record.inbound,
        );
        let label = super::domain::service(record.key.proto, port);
        ui.add(
            egui::Label::new(RichText::new(label).color(ink))
                .truncate()
                .selectable(false),
        );
    });
    row.col(|ui| {
        let ink = flow_tint::ink(ui, closed);
        let text = record
            .key
            .remote
            .map_or_else(|| "*".to_owned(), |a| a.to_string());
        ui.add(
            egui::Label::new(RichText::new(text).monospace().size(12.5).color(ink))
                .truncate()
                .selectable(false),
        );
    });
    row.col(|ui| {
        let ink = flow_tint::ink(ui, closed);
        let end = record.closed_at.unwrap_or(now);
        ui.add(
            egui::Label::new(
                RichText::new(fmt::age(fmt::since(record.first_seen, end))).color(ink),
            )
            .selectable(false),
        );
    });
    if counted {
        row.col(|ui| {
            let total = record.rx_total.zip(record.tx_total).map(|(rx, tx)| rx + tx);
            ui.add(
                egui::Label::new(
                    RichText::new(fmt::bytes(total)).color(flow_tint::ink(ui, closed)),
                )
                .selectable(false),
            );
        });
    }
}
