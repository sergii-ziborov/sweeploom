//! Details of the selected flow: facts, state strip and the copy button.

use std::time::SystemTime;

use eframe::egui::{self, RichText, Ui};

use super::ctx::NetCtx;
use super::domain;
use super::flow_history::{FlowKey, FlowRecord};
use super::flow_rows::is_loopback_flow;
use super::flow_timeline;
use super::flow_tint::{state_label, state_tone};
use super::flows_table::TableEvent;
use super::flows_view::Place;
use super::fmt;
use super::rewind_ghost;
use crate::theme;
use crate::widgets;
use sweeploom_core::NetProto;
use sweeploom_network::NameSource;

/// Draw the pane. Returns `Process` when the process link was clicked.
pub(crate) fn draw(
    ui: &mut Ui,
    ctx: &NetCtx,
    selected: Option<&FlowKey>,
    place: &Place,
) -> Option<TableEvent> {
    let with_process = place.with_process;
    let Some(key) = selected else {
        // A click only selects; opening is a second, explicit step.
        widgets::caption(ui, "Click a flow to see its timeline here.");
        if place.enter_opens {
            widgets::caption(
                ui,
                "Double-click it, or press Enter, to open it in the Inspector.",
            );
        }
        return None;
    };
    let Some(record) = ctx.history.get(key) else {
        match ctx.ghost() {
            Some(text) => rewind_ghost::banner(ui, text),
            None => {
                widgets::caption(ui, "This flow is no longer kept.");
            }
        }
        return None;
    };
    let now = ctx.view_now();
    title_row(ui, record, now);
    ui.add_space(6.0);
    let event = facts(ui, ctx, record, with_process, now);
    ui.add_space(8.0);
    ui.label(
        RichText::new("Last 5 min")
            .size(12.5)
            .color(theme::muted(ui)),
    );
    flow_timeline::draw(ui, ctx.history, record);
    ui.add_space(8.0);
    let mut event = event;
    ui.horizontal(|ui| {
        if place.enter_opens
            && widgets::button(ui, "Open in Inspector", true)
                .on_hover_text("Double-click the row or press Enter")
                .clicked()
        {
            event = Some(TableEvent::Open(*key));
        }
        if widgets::button(ui, "Copy 5-tuple", true).clicked() {
            ui.ctx().copy_text(copy_text(ctx, record));
        }
    });
    event
}

fn title_row(ui: &mut Ui, record: &FlowRecord, now: SystemTime) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Flow {}", record.no))
                .size(15.0)
                .strong(),
        );
        let proto = if record.key.proto == NetProto::Tcp {
            "TCP"
        } else {
            "UDP"
        };
        let held = fmt::since(record.state_since, now).as_secs();
        let tone = if record.is_closed() {
            theme::Tone::Muted
        } else {
            state_tone(record.state, held)
        };
        widgets::pill(ui, &format!("{proto} {}", state_label(record.state)), tone);
        if record.key.remote.is_some() {
            let direction = if record.inbound {
                "inbound"
            } else {
                "outbound"
            };
            ui.label(RichText::new(direction).size(12.5).color(theme::muted(ui)));
        }
        if is_loopback_flow(record) {
            ui.label(RichText::new("loopback").size(12.5).color(theme::muted(ui)));
        }
    });
}

fn facts(
    ui: &mut Ui,
    ctx: &NetCtx,
    record: &FlowRecord,
    with_process: bool,
    now: SystemTime,
) -> Option<TableEvent> {
    let mut event = None;
    let key = record.key;
    egui::Grid::new(("flow-facts", record.no))
        .num_columns(2)
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            if with_process {
                name(ui, "Process");
                let label = format!("{} \u{00b7} {}", record.process, record.pid);
                if widgets::pointer(ui.link(label)).clicked() {
                    event = Some(TableEvent::Process(key.owner));
                }
                ui.end_row();
            }
            value(ui, "Local", &key.local.to_string());
            let service = domain::service(
                key.proto,
                domain::service_port(&key.local, key.remote.as_ref(), record.inbound),
            );
            match key.remote {
                Some(remote) => value(ui, "Remote", &format!("{remote} \u{00b7} {service}")),
                None => value(ui, "Service", &service),
            }
            host_row(ui, record);
            value(ui, "First", &first_text(ctx, record, now));
            value(ui, "Last", &last_text(record, now));
            traffic_rows(ui, record);
            if let Some(link) = &record.link {
                value(ui, "Link", link);
            }
        });
    event
}

fn name(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
}

fn value(ui: &mut Ui, label: &str, text: &str) {
    name(ui, label);
    ui.add(egui::Label::new(text).wrap());
    ui.end_row();
}

fn host_row(ui: &mut Ui, record: &FlowRecord) {
    let Some(remote) = record.key.remote else {
        return;
    };
    let named = !record.host.is_empty() && record.host != remote.ip().to_string();
    let text = if named {
        // The cache can have dropped the lookup behind a name already shown;
        // "address" would then contradict it, so say nothing about the source.
        match domain::name_source(&remote) {
            NameSource::Address => record.host.clone(),
            source => format!("{} ({})", record.host, domain::source_label(source)),
        }
    } else {
        "No name known".to_owned()
    };
    value(ui, "Host", &text);
}

fn first_text(ctx: &NetCtx, record: &FlowRecord, now: SystemTime) -> String {
    let ago = fmt::age(fmt::since(record.first_seen, now));
    if record.preexisting {
        return format!("\u{2264} {ago} ago (open before SweepLoom started watching)");
    }
    let from = ctx.history.started().unwrap_or(record.first_seen);
    format!(
        "{ago} ago \u{00b7} +{}",
        fmt::offset(fmt::since(from, record.first_seen))
    )
}

fn last_text(record: &FlowRecord, now: SystemTime) -> String {
    match record.closed_at {
        Some(closed) => format!("closed {} ago", fmt::age(fmt::since(closed, now))),
        None => "now".to_owned(),
    }
}

fn traffic_rows(ui: &mut Ui, record: &FlowRecord) {
    let (Some(rx), Some(tx)) = (record.rx_total, record.tx_total.or(Some(0))) else {
        return;
    };
    let mut text = format!(
        "In {} \u{00b7} Out {}",
        fmt::bytes(Some(rx)),
        fmt::bytes(Some(tx))
    );
    if let Some((down, up)) = record.last_rate.filter(|_| !record.is_closed()) {
        text.push_str(&format!(" \u{00b7} {} now", fmt::rate(down + up)));
    }
    value(ui, "Bytes", &text);
}

/// The 5-tuple, with the moment it was copied at when the timeline shows a past one.
fn copy_text(ctx: &NetCtx, record: &FlowRecord) -> String {
    let line = five_tuple(record);
    match ctx.copy_suffix() {
        Some(suffix) => format!("{line}\n{suffix}"),
        None => line,
    }
}

/// `tcp 192.168.1.20:54013 -> 104.16.2.3:443`, for pasting into a ticket.
#[must_use]
pub(crate) fn five_tuple(record: &FlowRecord) -> String {
    let proto = if record.key.proto == NetProto::Tcp {
        "tcp"
    } else {
        "udp"
    };
    match record.key.remote {
        Some(remote) => format!("{proto} {} -> {remote}", record.key.local),
        None => format!("{proto} {} (no remote)", record.key.local),
    }
}
