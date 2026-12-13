//! The link modal: words, facts, filter and Watch alerts of one band of the
//! map (App to Service, or Service to Destination).

use super::flow_filter::term;
use super::node_facts::NodeFacts;
use super::node_rows::{Row, addresses, few, row};
use super::node_text::{self, plural};

/// `node.exe -> HTTPS -> your-server.de`, or without the last hop.
pub(super) fn title(app: &str, service: &str, dest: Option<&str>) -> String {
    match dest {
        Some(dest) => format!("{app} \u{203a} {service} \u{203a} {dest}"),
        None => format!("{app} \u{203a} {service}"),
    }
}

/// Second header line: processes and connections, and where a stage-1 band goes.
pub(super) fn subtitle(f: &NodeFacts, stage_one: bool) -> String {
    let procs = plural(f.members.len().max(1), "process", "processes");
    let seen = plural(f.seen(), "connection", "connections");
    if stage_one {
        let dests = plural(f.dest_total, "destination", "destinations");
        format!("{procs} \u{00b7} {seen} to {dests} in the last 5 min")
    } else {
        format!("{procs} \u{00b7} {seen} in the last 5 min")
    }
}

/// The "What this is" paragraph: who talked over what to whom, then the
/// service in plain words.
pub(super) fn what_this_is(app: &str, service: &str, dest: Option<&str>, f: &NodeFacts) -> String {
    let seen = plural(f.seen(), "connection", "connections");
    let who = match dest {
        Some(dest) => format!("{app} made {seen} over {service} to {dest}"),
        None => {
            let dests = plural(f.dest_total, "destination", "destinations");
            format!("{app} made {seen} over {service} to {dests}")
        }
    };
    format!(
        "{who} in the last 5 minutes. {}",
        node_text::service_text(service)
    )
}

/// The service, protocol and port, joined: HTTPS, TCP, port 443.
fn service_value(service: &str, f: &NodeFacts) -> String {
    let protos: Vec<&str> = f.protos.iter().copied().collect();
    let ports: Vec<&str> = f
        .ports
        .iter()
        .filter_map(|(label, _)| label.split(' ').next())
        .collect();
    let noun = if ports.len() == 1 { "port" } else { "ports" };
    let mut parts = vec![service.to_owned()];
    if !protos.is_empty() {
        parts.push(protos.join("/"));
    }
    if !ports.is_empty() {
        parts.push(format!("{noun} {}", ports.join(", ")));
    }
    parts.join(" \u{00b7} ")
}

/// The app with its first three pids: node.exe, pid 4120, 4188 +1.
fn app_value(app: &str, f: &NodeFacts) -> String {
    let pids: Vec<String> = f
        .members
        .iter()
        .take(3)
        .map(|k| k.pid.to_string())
        .collect();
    if pids.is_empty() {
        return app.to_owned();
    }
    let more = f.members.len().saturating_sub(pids.len());
    let more = if more > 0 {
        format!(" +{more}")
    } else {
        String::new()
    };
    format!("{app} \u{00b7} pid {}{more}", pids.join(", "))
}

/// The grid above the activity rows.
pub(super) fn rows(app: &str, service: &str, dest: Option<&str>, f: &NodeFacts) -> Vec<Row> {
    let mut out = vec![
        row("App", app_value(app, f)),
        row("Service", service_value(service, f)),
    ];
    if dest.is_some() {
        out.extend(node_text::network_rows(f));
        out.push(addresses(f));
    } else {
        out.push(row("Talks to", few(&f.dests, f.dest_total)));
    }
    out
}

/// The filter "Show in Flows" sets: the app (its pid when it is one process,
/// else its quoted name), the service and, for a stage-2 band, the
/// destination, so that Flows shows the connections the modal counts.
pub(super) fn filter(
    app: &str,
    single: bool,
    service: &str,
    dest: Option<&str>,
    f: &NodeFacts,
) -> String {
    let who = match f.members.as_slice() {
        [only] if single => format!("pid:{}", only.pid),
        _ => term(app),
    };
    match dest {
        Some(dest) => format!("{who} {} {}", term(service), term(dest)),
        None => format!("{who} {}", term(service)),
    }
}
