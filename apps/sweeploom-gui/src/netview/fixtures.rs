//! Deterministic flow sets for tests and the shot tour: about 40 flows over
//! three processes, five minutes of history at a 5 s cadence.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use sweeploom_core::{NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey};

use super::flow_history::{FlowHistory, FlowKey, Source};

/// Sample count: five minutes at 5 s, plus the first.
const SAMPLES: u64 = 61;

const HTTPS: [(&str, &str); 8] = [
    ("140.82.112.21", "lb-1.github.com"),
    ("140.82.112.5", "api.github.com"),
    ("104.16.2.3", "Cloudflare"),
    ("142.250.74.14", "fra16s51-in-f14.1e100.net"),
    ("151.101.1.91", "Fastly"),
    ("13.107.42.14", "Microsoft Corp."),
    ("104.18.20.226", "registry.npmjs.org"),
    ("18.66.2.5", "static.crates.io"),
];

/// One synthetic socket and when it lives (seconds after the first sample).
struct Spec {
    owner: usize,
    proto: NetProto,
    remote: Option<(&'static str, u16)>,
    host: &'static str,
    start: u64,
    end: Option<u64>,
    rate: u64,
    state: NetState,
    inbound: bool,
    local: &'static str,
}

fn spec(
    owner: usize,
    proto: NetProto,
    remote: Option<(&'static str, u16)>,
    host: &'static str,
) -> Spec {
    Spec {
        owner,
        proto,
        remote,
        host,
        start: 0,
        end: None,
        rate: 1200,
        state: NetState::Established,
        inbound: false,
        local: "192.168.1.20",
    }
}

fn specs() -> Vec<Spec> {
    let mut out = Vec::new();
    let mut hosts = |owner: usize, count: usize, closed: usize| {
        for k in 0..count {
            let (ip, host) = HTTPS[(k + owner * 2) % HTTPS.len()];
            let mut item = spec(owner, NetProto::Tcp, Some((ip, 443)), host);
            item.start = ((k * 37 + owner * 11) % 180) as u64;
            item.rate = 800 + (k as u64 * 7919 + owner as u64 * 104_729) % 90_000;
            if k < closed {
                item.end = Some(item.start + 70 + (k as u64 * 13) % 120);
            }
            out.push(item);
        }
    };
    hosts(0, 8, 2);
    hosts(1, 6, 1);
    hosts(2, 6, 1);
    for owner in 0..3 {
        let mut quic = spec(
            owner,
            NetProto::Udp,
            Some(("142.250.74.14", 443)),
            "fra16s51-in-f14.1e100.net",
        );
        quic.state = NetState::Bound;
        quic.rate = 150_000 + owner as u64 * 31_000;
        out.push(quic);
        for (ip, host) in [("1.1.1.1", "one.one.one.one"), ("8.8.8.8", "dns.google")] {
            let mut dns = spec(owner, NetProto::Udp, Some((ip, 53)), host);
            dns.state = NetState::Bound;
            dns.rate = 180;
            dns.start = owner as u64 * 20;
            out.push(dns);
        }
        let mut local = spec(
            owner,
            NetProto::Tcp,
            Some(("127.0.0.1", 61022)),
            "this computer",
        );
        local.local = "127.0.0.1";
        local.rate = 4000;
        out.push(local);
    }
    for (owner, proto, local, port, state) in [
        (0, NetProto::Tcp, "0.0.0.0", 5173, NetState::Listen),
        (1, NetProto::Tcp, "127.0.0.1", 9229, NetState::Listen),
        (2, NetProto::Udp, "0.0.0.0", 5353, NetState::Bound),
    ] {
        let mut item = spec(owner, proto, None, "");
        item.state = state;
        item.local = local;
        item.start = port; // stands in for the local port, see `address`
        out.push(item);
    }
    for owner in 0..2 {
        let mut waiting = spec(
            owner,
            NetProto::Tcp,
            Some(("104.16.2.3", 443)),
            "Cloudflare",
        );
        waiting.state = NetState::TimeWait;
        waiting.start = 150;
        out.push(waiting);
        let mut inbound = spec(
            0,
            NetProto::Tcp,
            Some(("127.0.0.1", 55_000 + owner as u16)),
            "this computer",
        );
        inbound.inbound = true;
        inbound.local = "127.0.0.1";
        inbound.rate = 2500;
        out.push(inbound);
    }
    out
}

fn is_listener(item: &Spec) -> bool {
    item.remote.is_none()
}

fn address(item: &Spec, index: usize) -> (SocketAddr, Option<SocketAddr>) {
    let local_port = if is_listener(item) {
        item.start as u16
    } else if item.inbound {
        5173
    } else {
        50_000 + index as u16
    };
    let local: SocketAddr = format!("{}:{local_port}", item.local)
        .parse()
        .expect("fixture address");
    let remote = item
        .remote
        .map(|(ip, port)| format!("{ip}:{port}").parse().expect("fixture address"));
    (local, remote)
}

fn flow_at(item: &Spec, index: usize, second: u64, bytes: bool) -> Option<NetFlow> {
    let start = if is_listener(item) { 0 } else { item.start };
    if second < start || item.end.is_some_and(|end| second >= end) {
        return None;
    }
    let (local, remote) = address(item, index);
    let alive = second - start;
    let state = match (item.state, item.proto) {
        (NetState::Established, NetProto::Tcp) if alive == 0 && start > 0 => NetState::SynSent,
        (state, _) => state,
    };
    let counted = bytes && remote.is_some() && !is_listener(item);
    Some(NetFlow {
        proto: item.proto,
        local,
        remote,
        state,
        inbound: item.inbound,
        host: item.host.to_owned(),
        rx_bytes: counted.then_some(item.rate * alive),
        tx_bytes: counted.then_some(item.rate * alive / 6),
        link: None,
    })
}

/// A history ending at `now`, with the owners' names.
pub(crate) fn history_at(
    owners: &[(ProcessKey, String)],
    bytes: bool,
    now: SystemTime,
) -> FlowHistory {
    let mut history = FlowHistory::default();
    let specs = specs();
    let first = now
        .checked_sub(Duration::from_secs((SAMPLES - 1) * 5))
        .unwrap_or(now);
    for step in 0..SAMPLES {
        let at = first + Duration::from_secs(step * 5);
        let nets: Vec<NetworkSnapshot> = (0..owners.len().min(3))
            .map(|owner| NetworkSnapshot {
                connections_available: true,
                byte_rate_available: bytes,
                flows: specs
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.owner == owner)
                    .filter_map(|(index, item)| flow_at(item, index, step * 5, bytes))
                    .collect(),
                ..NetworkSnapshot::default()
            })
            .collect();
        let sources = nets.iter().enumerate().map(|(owner, net)| Source {
            key: owners[owner].0,
            name: &owners[owner].1,
            net,
        });
        history.ingest_at(at, sources);
    }
    history
}

/// History ending now, for the shot tour.
pub(crate) fn history(owners: &[(ProcessKey, String)], bytes: bool) -> FlowHistory {
    history_at(owners, bytes, SystemTime::now())
}

/// Three owners with fixed keys, for tests.
#[cfg(test)]
pub(crate) fn owners() -> Vec<(ProcessKey, String)> {
    ["chrome.exe", "node.exe", "sweeploom.exe"]
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let key = ProcessKey {
                pid: 1000 + index as u32,
                started_at_unix_ms: 1_700_000_000_000,
            };
            (key, (*name).to_owned())
        })
        .collect()
}

/// The flow the shots select: the busiest with bytes, otherwise the oldest
/// open HTTPS connection.
pub(crate) fn showcase(history: &FlowHistory) -> Option<FlowKey> {
    let open_web = |record: &&super::flow_history::FlowRecord| {
        !record.is_closed()
            && record
                .key
                .remote
                .is_some_and(|addr| addr.port() == 443 && !addr.ip().is_loopback())
    };
    if history.bytes_available() {
        return history
            .iter()
            .max_by_key(|record| record.rx_total.unwrap_or(0) + record.tx_total.unwrap_or(0))
            .map(|record| record.key);
    }
    history
        .iter()
        .filter(open_web)
        .filter(|record| record.key.proto == NetProto::Tcp && !record.preexisting)
        .min_by_key(|record| record.no)
        .map(|record| record.key)
}
