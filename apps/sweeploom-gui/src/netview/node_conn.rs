//! The node modal's Connections tab: a caption and a table, newest first.

use eframe::egui::{self, Align, Id, Layout, RichText, Sense, Ui, vec2};
use egui_extras::Column;

use super::domain;
use super::flow_record::FlowRecord;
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
    let cols = columns(&view.open.node, facts.members.len(), counted);
    let selected_id = Id::new(("node-flow-selected", view.open.serial));
    let mut selected = ui.data(|data| data.get_temp::<crate::netview::FlowKey>(selected_id));
    fit::trailing(ui, 0.0, |ui, body| {
        let mut table = widgets::table(ui, &format!("node-conn-{}", view.open.serial))
            .striped(true)
            .resizable(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body)
            .max_scroll_height(body);
        for col in &cols {
            table = table.column(col.width());
        }
        table
            .header(ROW_H, |mut header| {
                for col in &cols {
                    header.col(|ui| {
                        ui.label(RichText::new(col.title()).strong());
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
                    for col in &cols {
                        row.col(|ui| cell(ui, *col, view, record));
                    }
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

/// One column of the table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Col {
    Dot,
    /// Where the connection goes: its host name, else its address.
    Remote,
    Process,
    Service,
    Host,
    Address,
    Age,
    Traffic,
}

impl Col {
    fn title(self) -> &'static str {
        match self {
            Self::Dot => "",
            Self::Remote => "Remote",
            Self::Process => "Process",
            Self::Service => "Service",
            Self::Host => "Host",
            Self::Address => "Address",
            Self::Age => "Age",
            Self::Traffic => "Traffic",
        }
    }

    fn width(self) -> Column {
        match self {
            Self::Dot => Column::exact(22.0),
            Self::Remote | Self::Process | Self::Host => {
                Column::initial(150.0).at_least(80.0).clip(true)
            }
            Self::Service => Column::exact(72.0),
            Self::Address => Column::remainder().at_least(110.0).clip(true),
            Self::Age => Column::exact(58.0),
            Self::Traffic => Column::exact(72.0),
        }
    }
}

/// The columns that tell rows apart. Rows of one app show where they go, rows
/// of one destination who went. A link already names its service, and its
/// app when that is one process, so those columns would repeat one value.
fn columns(node: &NodeRef, procs: usize, counted: bool) -> Vec<Col> {
    let mut cols = vec![Col::Dot];
    match node {
        NodeRef::Link { dest: None, .. } => cols.push(Col::Remote),
        NodeRef::Link { dest: Some(_), .. } => {
            if procs > 1 {
                cols.push(Col::Process);
            }
            cols.push(Col::Host);
        }
        NodeRef::App { .. } => cols.extend([Col::Remote, Col::Service]),
        _ => cols.extend([Col::Process, Col::Service]),
    }
    cols.extend([Col::Address, Col::Age]);
    if counted {
        cols.push(Col::Traffic);
    }
    cols
}

fn remote_text(record: &FlowRecord) -> String {
    if record.host.is_empty() {
        record
            .key
            .remote
            .map_or_else(String::new, |a| a.ip().to_string())
    } else {
        record.host.clone()
    }
}

/// One cell of one connection.
fn cell(ui: &mut Ui, col: Col, view: &View<'_>, record: &FlowRecord) {
    let closed = record.is_closed();
    let ink = flow_tint::ink(ui, closed);
    let plain = |ui: &mut Ui, text: String| {
        ui.add(
            egui::Label::new(RichText::new(text).color(ink))
                .truncate()
                .selectable(false),
        );
    };
    match col {
        Col::Dot => {
            let tone = if closed {
                Tone::Muted
            } else {
                flow_tint::state_tone(record.state, 0)
            };
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 4.0, theme::tone(ui, tone));
        }
        Col::Remote | Col::Host => plain(ui, remote_text(record)),
        Col::Process => plain(ui, format!("{} {}", record.process, record.pid)),
        Col::Service => {
            let port = domain::service_port(
                &record.key.local,
                record.key.remote.as_ref(),
                record.inbound,
            );
            plain(ui, domain::service(record.key.proto, port));
        }
        Col::Address => {
            let text = record
                .key
                .remote
                .map_or_else(|| "*".to_owned(), |a| a.to_string());
            ui.add(
                egui::Label::new(RichText::new(text).monospace().size(12.5).color(ink))
                    .truncate()
                    .selectable(false),
            );
        }
        Col::Age => {
            let now = view.net.history.now().unwrap_or(record.last_seen);
            let end = record.closed_at.unwrap_or(now);
            plain(ui, fmt::age(fmt::since(record.first_seen, end)));
        }
        Col::Traffic => {
            let total = record.rx_total.zip(record.tx_total).map(|(rx, tx)| rx + tx);
            plain(ui, fmt::bytes(total));
        }
    }
}

#[cfg(test)]
mod tests {
    use sweeploom_core::ProcessKey;

    use super::*;

    fn link(dest: Option<&str>) -> NodeRef {
        NodeRef::Link {
            app: "chrome.exe".to_owned(),
            rep: None,
            single: true,
            service: "HTTPS".to_owned(),
            dest: dest.map(str::to_owned),
        }
    }

    #[test]
    fn a_link_drops_the_columns_that_repeat_one_value() {
        let stage_one = columns(&link(None), 1, true);
        assert!(!stage_one.contains(&Col::Service) && !stage_one.contains(&Col::Process));
        assert!(stage_one.contains(&Col::Remote) && stage_one.contains(&Col::Address));
        let stage_two = columns(&link(Some("1e100.net")), 1, false);
        assert!(!stage_two.contains(&Col::Service) && !stage_two.contains(&Col::Process));
        assert!(stage_two.contains(&Col::Host) && !stage_two.contains(&Col::Traffic));
        // Several processes of the app: who made the connection varies again.
        assert!(columns(&link(Some("1e100.net")), 3, false).contains(&Col::Process));
        let app = NodeRef::App {
            name: "chrome.exe".to_owned(),
            rep: ProcessKey {
                pid: 1,
                started_at_unix_ms: 1,
            },
        };
        assert!(columns(&app, 1, false).contains(&Col::Service));
    }
}
