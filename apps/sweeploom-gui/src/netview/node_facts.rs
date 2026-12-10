//! What the node modal says about a node: one pass over the flows in scope.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::time::SystemTime;

use sweeploom_core::{NetProto, ProcessKey, ProcessSafetyClass};
use sweeploom_network::NameSource;

use super::ctx::NetCtx;
use super::domain;
use super::flow_history::{FlowKey, FlowRecord};
use super::flow_rows::is_loopback_flow;
use super::node::NodeRef;
use super::node_match::{Place, Tally, better, matches, place, record_source};
use super::node_text;

/// Most connections kept for the table.
const MAX_FLOWS: usize = 200;
/// Most addresses kept for a destination.
const MAX_ADDRESSES: usize = 32;

/// One member of an `Other` node.
#[derive(Clone, Debug)]
pub(super) struct MemberRow {
    /// Name as the map folded it.
    pub name: String,
    /// Connections in the window.
    pub count: usize,
    /// Bytes in the window, when the OS counts them.
    pub bytes: Option<u64>,
    /// A process of the app, for app members.
    pub rep: Option<ProcessKey>,
}

/// Everything the modal shows about one node.
#[derive(Clone, Debug, Default)]
pub(super) struct NodeFacts {
    pub title: String,
    pub active: usize,
    pub ended: usize,
    pub listening: usize,
    pub inbound: usize,
    pub rx: Option<u64>,
    pub tx: Option<u64>,
    pub first_seen: Option<SystemTime>,
    pub last_seen: Option<SystemTime>,
    /// App: every process with this name in scope.
    pub members: Vec<ProcessKey>,
    pub apps: Vec<(String, usize)>,
    pub services: Vec<(String, usize)>,
    pub dests: Vec<(String, usize)>,
    /// `443 (HTTPS)`, by connections.
    pub ports: Vec<(String, usize)>,
    /// `TCP` and `UDP`, whichever were seen.
    pub protos: BTreeSet<&'static str>,
    pub app_total: usize,
    pub service_total: usize,
    pub dest_total: usize,
    /// Destination: distinct addresses, at most 32.
    pub addresses: Vec<IpAddr>,
    pub source: Option<NameSource>,
    pub org: Option<&'static str>,
    pub hosted: Option<&'static str>,
    pub class: Option<ProcessSafetyClass>,
    /// Newest first, at most 200.
    pub flows: Vec<FlowKey>,
    /// Members of an `Other` node with their share.
    pub rows: Vec<MemberRow>,
}

impl NodeFacts {
    /// Connections seen: open and ended.
    pub(super) fn seen(&self) -> usize {
        self.active + self.ended
    }

    /// Every address is link-local (169.254/16 or fe80::/10).
    pub(super) fn link_local_only(&self) -> bool {
        !self.addresses.is_empty() && self.addresses.iter().all(|ip| link_local(*ip))
    }
}

/// 169.254/16 and fe80::/10.
pub(super) fn link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(addr) => addr.octets()[..2] == [169, 254],
        IpAddr::V6(addr) => (addr.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// One pass over the records in scope and in the window. Loopback records are
/// skipped unless `loopback`. O(4096).
pub(super) fn facts(ctx: &NetCtx<'_>, node: &NodeRef, loopback: bool) -> NodeFacts {
    let since = ctx.history.covered_since();
    let counted = ctx.history.bytes_available();
    let set: HashSet<&str> = match node {
        NodeRef::Other { members, .. } => members.iter().map(String::as_str).collect(),
        _ => HashSet::new(),
    };
    let mut out = NodeFacts {
        title: node_text::title(node),
        ..NodeFacts::default()
    };
    let mut apps = Tally::default();
    let mut services = Tally::default();
    let mut dests = Tally::default();
    let mut ports = Tally::default();
    let mut procs: HashMap<ProcessKey, usize> = HashMap::new();
    let mut flows: Vec<(SystemTime, u32, FlowKey)> = Vec::new();
    let mut per: HashMap<String, MemberRow> = HashMap::new();
    let mut first_remote = None;
    let mut source: Option<NameSource> = None;
    let mut port_names: HashMap<String, BTreeSet<String>> = HashMap::new();
    for record in ctx.records() {
        let late = record
            .closed_at
            .zip(since)
            .is_some_and(|(end, from)| end < from);
        if (!loopback && is_loopback_flow(record)) || late {
            continue;
        }
        let at = place(record);
        if !matches(node, &set, record, &at) {
            continue;
        }
        let Some(remote) = record.key.remote else {
            out.listening += usize::from(!record.is_closed());
            continue;
        };
        first_remote.get_or_insert(remote);
        source = better(source, record_source(record, &remote));
        let (active, ended) = if record.is_closed() { (0, 1) } else { (1, 0) };
        out.active += active;
        out.ended += ended;
        out.inbound += usize::from(record.inbound);
        let bytes = since
            .filter(|_| counted)
            .and_then(|from| ctx.history.window_bytes(record, from));
        if let Some((rx, tx)) = bytes {
            out.rx = Some(out.rx.unwrap_or(0) + rx);
            out.tx = Some(out.tx.unwrap_or(0) + tx);
        }
        out.first_seen = Some(
            out.first_seen
                .map_or(record.first_seen, |t| t.min(record.first_seen)),
        );
        let end = if record.is_closed() {
            record.last_seen
        } else {
            ctx.history.now().unwrap_or(record.last_seen)
        };
        out.last_seen = Some(out.last_seen.map_or(end, |t| t.max(end)));
        *procs.entry(record.key.owner).or_default() += 1;
        apps.add(record.process.clone());
        services.add(at.label.clone());
        let (port, name) = port_parts(record);
        out.protos.insert(if record.key.proto == NetProto::Tcp {
            "TCP"
        } else {
            "UDP"
        });
        ports.add(port.clone());
        port_names.entry(port).or_default().insert(name);
        if let Some(dest) = &at.dest {
            dests.add(dest.clone());
        }
        if !out.addresses.contains(&remote.ip()) && out.addresses.len() < MAX_ADDRESSES {
            out.addresses.push(remote.ip());
        }
        flows.push((record.first_seen, record.no, record.key));
        member_row(node, &mut per, record, &at, bytes);
    }
    flows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    out.flows = flows.into_iter().take(MAX_FLOWS).map(|f| f.2).collect();
    let mut keys: Vec<_> = procs.into_iter().collect();
    keys.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.pid.cmp(&b.0.pid)));
    out.members = keys.into_iter().map(|(key, _)| key).collect();
    (out.app_total, out.service_total, out.dest_total) =
        (apps.total(), services.total(), dests.total());
    (out.apps, out.services, out.dests, out.ports) =
        (apps.top(), services.top(), dests.top(), ports.top());
    out.rows = member_rows(node, per);
    out.ports = port_labels(out.ports, port_names);
    describe(ctx, node, first_remote, &mut out);
    // The name the title shows came from the connections, not only from today's
    // resolver cache: say where it really came from.
    out.source = source.or(out.source);
    out
}

/// `443 (HTTPS, QUIC)`: each port once, with every service seen on it.
fn port_labels(
    ports: Vec<(String, usize)>,
    mut names: HashMap<String, BTreeSet<String>>,
) -> Vec<(String, usize)> {
    ports
        .into_iter()
        .map(|(port, n)| {
            let named: Vec<String> = names.remove(&port).into_iter().flatten().collect();
            (format!("{port} ({})", named.join(", ")), n)
        })
        .collect()
}

/// The port number and the service name for it (`TCP`/`UDP` when it has none).
/// Services that share a port (HTTPS and QUIC on 443) are listed together.
fn port_parts(record: &FlowRecord) -> (String, String) {
    let key = &record.key;
    let port = domain::service_port(&key.local, key.remote.as_ref(), record.inbound);
    let name = domain::service(key.proto, port);
    let name = if name.contains('/') || name == "-" {
        if key.proto == NetProto::Tcp {
            "TCP"
        } else {
            "UDP"
        }
        .to_owned()
    } else {
        name
    };
    (port.to_string(), name)
}

fn member_row(
    node: &NodeRef,
    per: &mut HashMap<String, MemberRow>,
    record: &FlowRecord,
    at: &Place,
    bytes: Option<(u64, u64)>,
) {
    let NodeRef::Other { col, .. } = node else {
        return;
    };
    let name = match col {
        0 => record.process.clone(),
        1 => at.label.clone(),
        _ => at.dest.clone().unwrap_or_default(),
    };
    let row = per.entry(name.clone()).or_insert_with(|| MemberRow {
        name,
        count: 0,
        bytes: None,
        rep: (*col == 0).then_some(record.key.owner),
    });
    row.count += 1;
    if let Some((rx, tx)) = bytes {
        row.bytes = Some(row.bytes.unwrap_or(0) + rx + tx);
    }
}

/// Members in the order the map listed them, with the ones that had no
/// connection in the window left at zero.
fn member_rows(node: &NodeRef, mut per: HashMap<String, MemberRow>) -> Vec<MemberRow> {
    let NodeRef::Other { members, .. } = node else {
        return Vec::new();
    };
    let mut rows: Vec<MemberRow> = members
        .iter()
        .map(|name| {
            per.remove(name).unwrap_or_else(|| MemberRow {
                name: name.clone(),
                count: 0,
                bytes: None,
                rep: None,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// Name source, organisation, hosting and the app's class.
fn describe(
    ctx: &NetCtx<'_>,
    node: &NodeRef,
    remote: Option<std::net::SocketAddr>,
    out: &mut NodeFacts,
) {
    if let Some(remote) = remote {
        out.source = Some(domain::name_source(&remote));
        out.org = sweeploom_network::owner_of(remote.ip());
    }
    if let NodeRef::Dest { group }
    | NodeRef::Link {
        dest: Some(group), ..
    } = node
    {
        out.hosted = node_text::hosting_of(group);
    }
    if let NodeRef::App { rep, .. } = node {
        out.class = ctx
            .snapshot
            .and_then(|set| set.processes.iter().find(|p| p.key == *rep))
            .map(|p| p.safety_class);
    }
}
