//! Plain-word explanations for the node modal. Words only: no lookups.

use sweeploom_core::ProcessSafetyClass;
use sweeploom_network::NameSource;

use super::node::NodeRef;
use super::node_facts::NodeFacts;
use super::node_link as link;
use super::node_rows::{Row, row};

/// Hosting networks by the registrable domain a destination is grouped under.
const HOSTING: [(&str, &str); 7] = [
    ("amazonaws.com", "AWS"),
    ("1e100.net", "Google Cloud"),
    ("googleusercontent.com", "Google Cloud"),
    ("cloudapp.azure.com", "Azure"),
    ("cloudfront.net", "AWS CloudFront"),
    ("akamaitechnologies.com", "Akamai"),
    ("fastly.net", "Fastly"),
];

/// One sentence per well-known service label of `domain::service`.
const SERVICES: [(&str, &str); 22] = [
    ("-", "No port number was reported for these connections."),
    (
        "HTTP",
        "Plain web traffic. It is not encrypted, so anyone on the path can read it.",
    ),
    (
        "HTTPS",
        "Encrypted web traffic. Browsers, apps and updaters use it for almost everything online.",
    ),
    (
        "HTTP-alt",
        "A second port for web traffic. Local dev servers and admin pages often use it.",
    ),
    (
        "HTTPS-alt",
        "A second port for encrypted web traffic, often used by admin pages and dev servers.",
    ),
    (
        "DoT",
        "DNS over TLS: encrypted lookups that turn names into addresses.",
    ),
    (
        "SSH",
        "Secure Shell: remote logins, file copies and git over SSH.",
    ),
    (
        "RDP",
        "Remote Desktop: someone controlling a screen from afar. Expected only if you set it up.",
    ),
    (
        "Postgres",
        "PostgreSQL database traffic: usually a dev database or a server your app uses.",
    ),
    (
        "MySQL",
        "MySQL database traffic: usually a dev database or a server your app uses.",
    ),
    (
        "Redis",
        "Redis traffic: a fast cache or queue, usually on your own machine or a server your app uses.",
    ),
    (
        "MongoDB",
        "MongoDB database traffic: usually a dev database or a server your app uses.",
    ),
    (
        "git",
        "The git protocol: fetching or pushing code. It is not encrypted.",
    ),
    ("IMAPS", "Encrypted email retrieval (IMAP over TLS)."),
    ("SMTP", "Sending email through a mail server."),
    (
        "push",
        "Push notifications: a long-lived connection Google services keep open to deliver messages.",
    ),
    (
        "DNS",
        "Name lookups: turning names such as github.com into addresses.",
    ),
    (
        "QUIC",
        "Encrypted web traffic over UDP. Chrome and Google services use it like HTTPS.",
    ),
    (
        "mDNS",
        "Multicast DNS: devices on your local network announcing themselves (printers, speakers, Bonjour).",
    ),
    (
        "NTP",
        "Clock sync: asking a time server for the correct time.",
    ),
    (
        "SSDP",
        "Device discovery on the local network (UPnP): finding routers, TVs and speakers.",
    ),
    (
        "STUN",
        "Helps calls and peer-to-peer apps find a way through routers.",
    ),
];

/// Kind chip of the header.
pub(super) fn kind(node: &NodeRef) -> &'static str {
    match node {
        NodeRef::App { .. } => "App",
        NodeRef::Service { .. } => "Service",
        NodeRef::Dest { .. } => "Destination",
        NodeRef::Link { .. } => "Link",
        NodeRef::Other { .. } => "Other",
    }
}

/// Title of the header.
pub(super) fn title(node: &NodeRef) -> String {
    match node {
        NodeRef::App { name, .. } => name.clone(),
        NodeRef::Service { label } => label.clone(),
        NodeRef::Dest { group } => group.clone(),
        NodeRef::Link {
            app, service, dest, ..
        } => link::title(app, service, dest.as_deref()),
        NodeRef::Other { label, .. } => label.clone(),
    }
}

pub(super) fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// Second header line.
pub(super) fn subtitle(node: &NodeRef, f: &NodeFacts) -> String {
    let seen = plural(f.seen(), "connection", "connections");
    match node {
        NodeRef::App { .. } => {
            let procs = f.members.len().max(1);
            let dests = plural(f.dest_total, "destination", "destinations");
            format!(
                "{} \u{00b7} {seen} to {dests} in the last 5 min",
                plural(procs, "process", "processes")
            )
        }
        NodeRef::Service { .. } => {
            format!(
                "{seen} from {} in the last 5 min",
                plural(f.app_total, "app", "apps")
            )
        }
        NodeRef::Dest { .. } => format!(
            "{} \u{00b7} {seen} seen in the last 5 min",
            plural(f.addresses.len(), "address", "addresses")
        ),
        NodeRef::Link { dest, .. } => link::subtitle(f, dest.is_none()),
        NodeRef::Other { members, .. } => {
            format!("{} folded together \u{00b7} {seen}", members.len())
        }
    }
}

/// Role of an app in plain words, from the classes a live sample produces.
fn role(class: Option<ProcessSafetyClass>) -> &'static str {
    match class {
        Some(ProcessSafetyClass::SystemCritical) => "a system-critical process",
        Some(ProcessSafetyClass::Agent) => "an agent process",
        Some(ProcessSafetyClass::DeveloperTool) => "a developer tool",
        _ => "a program",
    }
}

/// The sentence of a well-known service label.
pub(super) fn known_service(label: &str) -> Option<&'static str> {
    SERVICES
        .iter()
        .find(|(name, _)| *name == label)
        .map(|(_, text)| *text)
}

pub(super) fn service_text(label: &str) -> String {
    if let Some(text) = known_service(label) {
        return text.to_owned();
    }
    let port = label.rsplit('/').next().unwrap_or(label);
    format!("Port {port} has no well-known meaning; the app chose it.")
}

/// Hosting provider behind a destination group, by its domain.
pub(super) fn hosting_of(group: &str) -> Option<&'static str> {
    let group = group.to_ascii_lowercase();
    HOSTING
        .iter()
        .find(|(domain, _)| group == *domain || group.ends_with(&format!(".{domain}")))
        .map(|(_, provider)| *provider)
}

fn dest_text(f: &NodeFacts) -> String {
    match f.source {
        Some(NameSource::Local) if f.link_local_only() => "A device on your local network segment.".to_owned(),
        Some(NameSource::Local) => "This computer: programs talking to each other. Nothing leaves the machine.".to_owned(),
        Some(NameSource::ReverseDns) => "The name is a reverse DNS label the owner of the address published. It is not necessarily the name the app asked for.".to_owned(),
        Some(NameSource::Owner) => format!(
            "The address is in a range SweepLoom knows belongs to {}.",
            f.org.unwrap_or("a known network")
        ),
        Some(NameSource::Address) => "SweepLoom found no name for this address. The app may still have used a name. SweepLoom does not see DNS lookups, and many cloud servers have no reverse name.".to_owned(),
        None => "SweepLoom has no connection to this destination in the window.".to_owned(),
    }
}

/// The "What this is" paragraph.
pub(super) fn what_this_is(node: &NodeRef, f: &NodeFacts) -> String {
    match node {
        NodeRef::App { name, .. } => format!(
            "{name} is {}. SweepLoom saw it make {} to {} in the last 5 minutes.",
            role(f.class),
            plural(f.seen(), "connection", "connections"),
            plural(f.dest_total, "destination", "destinations"),
        ),
        NodeRef::Service { label } => service_text(label),
        NodeRef::Dest { .. } => dest_text(f),
        NodeRef::Link {
            app, service, dest, ..
        } => link::what_this_is(app, service, dest.as_deref(), f),
        NodeRef::Other { col, members, .. } => {
            let what = match col {
                0 => "apps",
                1 => "services",
                _ => "destinations",
            };
            format!(
                "{} smaller {what} folded together to keep the map readable.",
                members.len()
            )
        }
    }
}

/// The `Network name` rows of a destination: where the name comes from, said honestly.
pub(super) fn network_rows(f: &NodeFacts) -> Vec<Row> {
    let mut out = Vec::new();
    let name = f.title.clone();
    let mut named = |label: &'static str, value: String, note: Option<&'static str>| {
        out.push(Row { label, value, note });
    };
    match f.source {
        Some(NameSource::ReverseDns) => named(
            "Network name",
            name,
            Some("claimed by the address owner, not verified"),
        ),
        Some(NameSource::Owner) => named(
            "Network",
            f.org.map_or(name, str::to_owned),
            Some("from the address range"),
        ),
        Some(NameSource::Address) => named("Network name", "none found".to_owned(), None),
        _ => {}
    }
    if let Some(provider) = f.hosted {
        out.push(row("Hosted on", provider.to_owned()));
    }
    out
}
