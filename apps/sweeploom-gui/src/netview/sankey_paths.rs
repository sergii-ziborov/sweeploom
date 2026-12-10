//! Flows folded into paths: app, service and destination, with weights.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use sweeploom_core::ProcessKey;
use sweeploom_network::NameSource;

use super::ctx::NetCtx;
use super::domain;
use super::flow_rows::is_loopback_flow;

/// What a band's thickness measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Weight {
    /// Bytes moved in the window. Only when the OS counts them per connection.
    Bytes,
    /// Distinct connections in the window.
    Connections,
}

/// App, service and destination of a set of connections.
#[derive(Clone, Debug)]
pub(crate) struct SankeyPath {
    /// A process of the app, and the app's name.
    pub process: (ProcessKey, String),
    /// Processes folded into the app.
    pub procs: u32,
    /// Service name.
    pub service: String,
    /// Destination group.
    pub dest: String,
    /// How the destination name was found.
    pub source: Option<NameSource>,
    /// Weight: bytes or connections.
    pub value: f64,
    /// Connections.
    pub count: u32,
    /// Bytes in the window.
    pub bytes: u64,
}

/// Fold the flows in scope into paths. Loopback goes only with `loopback`.
/// Bytes need `Weight::Bytes` and an OS that counts them.
pub(crate) fn collect(ctx: &NetCtx, weight: Weight, loopback: bool) -> Vec<SankeyPath> {
    let Some(since) = ctx.history.covered_since() else {
        return Vec::new();
    };
    let use_bytes = weight == Weight::Bytes && ctx.history.bytes_available();
    let mut folded: BTreeMap<(String, String, String), SankeyPath> = BTreeMap::new();
    let mut owners: HashMap<String, HashMap<ProcessKey, u32>> = HashMap::new();
    for record in ctx.records() {
        let Some(remote) = record.key.remote else {
            continue;
        };
        if (!loopback && is_loopback_flow(record)) || overlaps(record.closed_at, since) {
            continue;
        }
        let bytes = ctx
            .history
            .window_bytes(record, since)
            .map_or(0, |(rx, tx)| rx + tx);
        let value = if use_bytes { bytes as f64 } else { 1.0 };
        if value <= 0.0 {
            continue;
        }
        let port = domain::service_port(&record.key.local, Some(&remote), record.inbound);
        let service = domain::service(record.key.proto, port);
        let host = if record.host.is_empty() {
            remote.ip().to_string()
        } else {
            record.host.clone()
        };
        let dest = domain::group(&host);
        *owners
            .entry(record.process.clone())
            .or_default()
            .entry(record.key.owner)
            .or_default() += 1;
        let path = folded
            .entry((record.process.clone(), service.clone(), dest.clone()))
            .or_insert_with(|| SankeyPath {
                process: (record.key.owner, record.process.clone()),
                procs: 0,
                service,
                dest,
                source: Some(domain::name_source(&remote)),
                value: 0.0,
                count: 0,
                bytes: 0,
            });
        path.value += value;
        path.count += 1;
        path.bytes += bytes;
    }
    let mut paths: Vec<SankeyPath> = folded.into_values().collect();
    for path in &mut paths {
        if let Some(keys) = owners.get(&path.process.1) {
            path.procs = u32::try_from(keys.len()).unwrap_or(u32::MAX);
            let best = keys
                .iter()
                .max_by_key(|(key, hits)| (**hits, std::cmp::Reverse(key.pid)));
            if let Some((key, _)) = best {
                path.process.0 = *key;
            }
        }
    }
    paths
}

/// True when a flow closed before the window began.
fn overlaps(closed: Option<SystemTime>, since: SystemTime) -> bool {
    closed.is_some_and(|closed| closed < since)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::super::ctx::NetCtx;
    use super::super::fixtures;
    use super::*;

    fn history() -> crate::netview::FlowHistory {
        let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        fixtures::history_at(&fixtures::owners(), false, at)
    }

    #[test]
    fn connections_are_the_weight_when_the_os_counts_no_bytes() {
        let history = history();
        let ctx = NetCtx::new(&history, None, None);
        let by_bytes = collect(&ctx, Weight::Bytes, true);
        let by_count = collect(&ctx, Weight::Connections, true);
        assert!(!by_count.is_empty());
        assert_eq!(by_bytes.len(), by_count.len());
        let value: f64 = by_bytes.iter().map(|p| p.value).sum();
        let count: u32 = by_bytes.iter().map(|p| p.count).sum();
        assert_eq!(value as u32, count);
        assert!(by_count.iter().all(|p| p.process.1.ends_with(".exe")));
    }

    #[test]
    fn loopback_is_filtered_when_the_toggle_is_off() {
        let history = history();
        let ctx = NetCtx::new(&history, None, None);
        let with = collect(&ctx, Weight::Connections, true);
        let without = collect(&ctx, Weight::Connections, false);
        assert!(with.iter().any(|p| p.dest == "this computer"));
        assert!(without.iter().all(|p| p.dest != "this computer"));
    }

    #[test]
    fn bytes_weight_follows_the_window_sum() {
        let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let history = fixtures::history_at(&fixtures::owners(), true, at);
        assert!(history.bytes_available());
        let ctx = NetCtx::new(&history, None, None);
        let paths = collect(&ctx, Weight::Bytes, true);
        assert!(paths.iter().all(|p| p.value > 0.0 && p.bytes > 0));
    }
}
