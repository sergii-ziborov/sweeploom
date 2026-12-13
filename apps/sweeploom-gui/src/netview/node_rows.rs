//! The Details grid of a node and the text behind the Copy button.

use std::net::IpAddr;
use std::time::SystemTime;

use super::ctx::NetCtx;
use super::domain;
use super::fmt;
use super::node::NodeRef;
use super::node_facts::NodeFacts;
use super::node_link as link;
use super::node_text;
use crate::format::format_bytes;

/// One `label  value` row of the Details grid.
pub(super) struct Row {
    pub label: &'static str,
    pub value: String,
    /// Muted text after the value.
    pub note: Option<&'static str>,
}

pub(super) fn row(label: &'static str, value: String) -> Row {
    Row {
        label,
        value,
        note: None,
    }
}

/// `a, b, c +2` from a top list whose full size is `total`.
pub(super) fn few(list: &[(String, usize)], total: usize) -> String {
    let shown: Vec<&str> = list.iter().take(3).map(|(name, _)| name.as_str()).collect();
    let more = total.saturating_sub(shown.len());
    if more > 0 {
        format!("{} +{more}", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// The grid of a node, in reading order.
pub(super) fn rows(node: &NodeRef, f: &NodeFacts, now: Option<SystemTime>) -> Vec<Row> {
    let mut out = Vec::new();
    match node {
        NodeRef::App { .. } => {
            if f.members.len() > 1 {
                out.push(row("Processes", f.members.len().to_string()));
            }
            out.push(row("Talks to", few(&f.dests, f.dest_total)));
            out.push(row("Ports", few(&f.ports, f.ports.len())));
        }
        NodeRef::Service { .. } => {
            out.push(row("Apps", few(&f.apps, f.app_total)));
            out.push(row("Talks to", few(&f.dests, f.dest_total)));
        }
        NodeRef::Dest { .. } => {
            out.extend(node_text::network_rows(f));
            out.push(addresses(f));
            out.push(row("Ports", few(&f.ports, f.ports.len())));
            out.push(row("Apps", few(&f.apps, f.app_total)));
        }
        NodeRef::Link {
            app, service, dest, ..
        } => {
            out.extend(link::rows(app, service, dest.as_deref(), f));
        }
        NodeRef::Other { .. } => {}
    }
    out.extend(activity_rows(f, now));
    out
}

/// `a, b, c +2` addresses of a destination.
pub(super) fn addresses(f: &NodeFacts) -> Row {
    let shown: Vec<String> = f.addresses.iter().take(3).map(IpAddr::to_string).collect();
    let more = f.addresses.len().saturating_sub(shown.len());
    let more = if more > 0 {
        format!(" +{more}")
    } else {
        String::new()
    };
    row("Addresses", format!("{}{more}", shown.join(", ")))
}

fn activity_rows(f: &NodeFacts, now: Option<SystemTime>) -> Vec<Row> {
    let mut active = format!("{} active now \u{00b7} {} ended", f.active, f.ended);
    if f.listening > 0 {
        active.push_str(&format!(" \u{00b7} {} listening", f.listening));
    }
    let traffic = match (f.rx, f.tx) {
        (Some(rx), Some(tx)) => format!(
            "Received {} \u{00b7} Sent {}",
            format_bytes(rx),
            format_bytes(tx)
        ),
        _ => "Needs admin rights".to_owned(),
    };
    let ago = |at: Option<SystemTime>| match (at, now) {
        (Some(at), Some(now)) => format!("{} ago", fmt::age(fmt::since(at, now))),
        _ => "-".to_owned(),
    };
    let last = if f.active > 0 {
        "now".to_owned()
    } else {
        ago(f.last_seen)
    };
    vec![
        Row {
            note: Some("last 5 min, as sampled"),
            ..row("Activity", active)
        },
        row("Traffic", traffic),
        row(
            "Seen",
            format!("first {} \u{00b7} last {last}", ago(f.first_seen)),
        ),
    ]
}

/// Plain text for the Copy button: title, facts and up to 20 connections.
pub(super) fn copy_text(ctx: &NetCtx<'_>, node: &NodeRef, f: &NodeFacts) -> String {
    let mut lines = vec![
        format!("{} ({})", f.title, node_text::kind(node)),
        node_text::subtitle(node, f),
    ];
    for r in rows(node, f, ctx.history.now()) {
        lines.push(format!("{}: {}", r.label, r.value));
    }
    for key in f.flows.iter().take(20) {
        let Some(record) = ctx.history.get(key) else {
            continue;
        };
        let port = domain::service_port(&key.local, key.remote.as_ref(), record.inbound);
        lines.push(format!(
            "{} \u{00b7} {} \u{00b7} {} \u{00b7} {}",
            record.process,
            domain::service(key.proto, port),
            key.remote.map_or_else(|| "*".to_owned(), |a| a.to_string()),
            record.host,
        ));
    }
    lines.join("\n")
}
