//! Which flows belong to a node, and the counters a pass over them fills.

use std::collections::{HashMap, HashSet};

use sweeploom_network::NameSource;

use super::domain;
use super::flow_history::FlowRecord;
use super::node::NodeRef;

/// Names listed per top-N row.
const TOP: usize = 6;

/// Counts per name, largest first, then by name.
#[derive(Default)]
pub(super) struct Tally(HashMap<String, usize>);

impl Tally {
    pub(super) fn add(&mut self, name: String) {
        *self.0.entry(name).or_default() += 1;
    }

    pub(super) fn total(&self) -> usize {
        self.0.len()
    }

    pub(super) fn top(self) -> Vec<(String, usize)> {
        let mut all: Vec<_> = self.0.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all.truncate(TOP);
        all
    }
}

/// Where a flow sits on the map.
pub(super) struct Place {
    pub(super) label: String,
    pub(super) dest: Option<String>,
}

pub(super) fn place(record: &FlowRecord) -> Place {
    let key = &record.key;
    let port = domain::service_port(&key.local, key.remote.as_ref(), record.inbound);
    let dest = key.remote.map(|remote| {
        let host = if record.host.is_empty() {
            remote.ip().to_string()
        } else {
            record.host.clone()
        };
        domain::group(&host)
    });
    Place {
        label: domain::service(key.proto, port),
        dest,
    }
}

pub(super) fn matches(
    node: &NodeRef,
    set: &HashSet<&str>,
    record: &FlowRecord,
    at: &Place,
) -> bool {
    match node {
        NodeRef::App { name, .. } => record.process == *name,
        NodeRef::Service { label } => at.label == *label,
        NodeRef::Dest { group } => at.dest.as_deref() == Some(group.as_str()),
        NodeRef::Link {
            app, service, dest, ..
        } => {
            record.process == *app
                && at.label == *service
                && dest
                    .as_deref()
                    .is_none_or(|dest| at.dest.as_deref() == Some(dest))
        }
        NodeRef::Other { col: 0, .. } => set.contains(record.process.as_str()),
        NodeRef::Other { col: 1, .. } => set.contains(at.label.as_str()),
        NodeRef::Other { .. } => at.dest.as_deref().is_some_and(|dest| set.contains(dest)),
    }
}

/// Where the name of this record's destination came from. A record that carries
/// a host name had it resolved, even when the cache has since dropped it.
pub(super) fn record_source(record: &FlowRecord, remote: &std::net::SocketAddr) -> NameSource {
    let live = domain::name_source(remote);
    let named = !record.host.is_empty() && record.host != remote.ip().to_string();
    if live == NameSource::Address && named {
        NameSource::ReverseDns
    } else {
        live
    }
}

/// The more informative of two sources: a name beats an owner beats a label
/// beats nothing.
pub(super) fn better(old: Option<NameSource>, new: NameSource) -> Option<NameSource> {
    let rank = |s: NameSource| match s {
        NameSource::ReverseDns => 3,
        NameSource::Owner => 2,
        NameSource::Local => 1,
        NameSource::Address => 0,
    };
    Some(old.filter(|old| rank(*old) >= rank(new)).unwrap_or(new))
}
