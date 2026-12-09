//! Build `NetFlow` rows from platform endpoints: direction, host, per-connection bytes.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};

use sweeploom_core::{NetFlow, NetProto, NetState};

use super::{Endpoint, names};

/// Flows kept per process. Hitting it sets `flows_truncated`.
pub(crate) const MAX_FLOWS_PER_PID: usize = 1_024;

/// `(local ip, local port, remote ip, remote port)`. No IPv6 scope id, so the
/// ESTATS rows join the socket table rows.
pub(crate) type ConnKey = (IpAddr, u16, IpAddr, u16);

/// Per-pid byte deltas (`None`: no byte capability) and per-connection totals.
pub(crate) type ByteMaps = (
    Option<HashMap<u32, (u64, u64)>>,
    HashMap<ConnKey, (u64, u64)>,
);

/// Key of a connected endpoint.
pub(crate) fn conn_key(local: SocketAddr, remote: SocketAddr) -> ConnKey {
    (local.ip(), local.port(), remote.ip(), remote.port())
}

/// Flows of one process and whether the per-process cap cut the list.
///
/// `per_conn` is `None` when the platform has no per-connection counters;
/// then every flow reports `None` bytes rather than zero.
pub(crate) fn build(
    endpoints: &[Endpoint],
    per_conn: Option<&HashMap<ConnKey, (u64, u64)>>,
) -> (Vec<NetFlow>, bool) {
    let listening: HashSet<u16> = endpoints
        .iter()
        .filter(|item| item.proto == NetProto::Tcp && item.state == NetState::Listen)
        .map(|item| item.local_port)
        .collect();
    let mut out = Vec::new();
    let mut truncated = false;
    for endpoint in endpoints {
        if endpoint.local_port == 0 && endpoint.remote_addr.is_none() {
            continue;
        }
        if out.len() == MAX_FLOWS_PER_PID {
            truncated = true;
            break;
        }
        out.push(flow_of(endpoint, &listening, per_conn));
    }
    (out, truncated)
}

fn flow_of(
    endpoint: &Endpoint,
    listening: &HashSet<u16>,
    per_conn: Option<&HashMap<ConnKey, (u64, u64)>>,
) -> NetFlow {
    let remote = endpoint.remote_addr;
    let inbound = endpoint.proto == NetProto::Tcp
        && remote.is_some()
        && listening.contains(&endpoint.local_port);
    let bytes = match (endpoint.proto, remote, per_conn) {
        (NetProto::Tcp, Some(remote), Some(map)) => {
            map.get(&conn_key(endpoint.local, remote)).copied()
        }
        _ => None,
    };
    NetFlow {
        proto: endpoint.proto,
        local: endpoint.local,
        remote,
        state: endpoint.state,
        inbound,
        host: remote.map_or_else(String::new, |addr| names::present_ip(addr.ip())),
        rx_bytes: bytes.map(|pair| pair.0),
        tx_bytes: bytes.map(|pair| pair.1),
        link: endpoint.link.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tcp(local: &str, remote: Option<&str>, state: NetState) -> Endpoint {
        Endpoint::new(
            NetProto::Tcp,
            local.parse().unwrap(),
            remote.map(|item| item.parse().unwrap()),
            state,
            None,
        )
    }

    #[test]
    fn direction_bytes_and_udp() {
        let endpoints = vec![
            tcp("0.0.0.0:8795", None, NetState::Listen),
            tcp(
                "10.0.0.2:8795",
                Some("10.0.0.9:51000"),
                NetState::Established,
            ),
            tcp("10.0.0.2:52000", Some("1.2.3.4:443"), NetState::Established),
            Endpoint::new(
                NetProto::Udp,
                "0.0.0.0:5353".parse().unwrap(),
                None,
                NetState::Bound,
                None,
            ),
            Endpoint::link_only("Wi-Fi (en0)".to_owned()),
        ];
        let mut map = HashMap::new();
        let local: SocketAddr = "10.0.0.2:52000".parse().unwrap();
        map.insert(conn_key(local, "1.2.3.4:443".parse().unwrap()), (10, 20));
        let (flows, cut) = build(&endpoints, Some(&map));
        assert!(!cut);
        assert_eq!(flows.len(), 4, "the link-only socket is not a flow");
        assert!(flows[1].inbound);
        assert!(!flows[2].inbound);
        assert_eq!((flows[2].rx_bytes, flows[2].tx_bytes), (Some(10), Some(20)));
        assert_eq!(flows[1].rx_bytes, None, "no row means unknown, not zero");
        assert_eq!(flows[3].proto, NetProto::Udp);
        assert_eq!(flows[3].state, NetState::Bound);
        assert!(flows[0].host.is_empty());
        let (without, _) = build(&endpoints, None);
        assert_eq!(without[2].rx_bytes, None);
    }

    #[test]
    fn cap_sets_truncated() {
        let endpoints: Vec<Endpoint> = (0..=MAX_FLOWS_PER_PID)
            .map(|index| {
                let local = format!("10.0.0.2:{}", 20_000 + index);
                tcp(&local, Some("1.2.3.4:443"), NetState::Established)
            })
            .collect();
        let (flows, cut) = build(&endpoints, None);
        assert!(cut);
        assert_eq!(flows.len(), MAX_FLOWS_PER_PID);
        let (flows, cut) = build(&endpoints[..MAX_FLOWS_PER_PID], None);
        assert!(!cut);
        assert_eq!(flows.len(), MAX_FLOWS_PER_PID);
    }
}
