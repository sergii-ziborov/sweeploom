//! Derive-or-intern of the per-process network summaries.
//!
//! `NetworkSnapshot` repeats what its flows say as `listening_ports`,
//! `remotes`, `peers` and `links`. When the flows give back exactly the
//! recorded summary (the rules of `sweeploom_network::snapshot_from`), a frame
//! stores nothing for it; otherwise the summary is interned by content. So a
//! materialized snapshot is exact either way.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::size_of;

use sweeploom_core::{NetFlow, NetPeer, NetProto, NetState, NetworkSnapshot};

/// The summary fields of a `NetworkSnapshot`.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Legacy {
    pub listening_ports: Vec<u16>,
    pub remotes: Vec<String>,
    pub peers: Vec<NetPeer>,
    pub links: Vec<String>,
}

impl Legacy {
    /// The summary of `net`, copied.
    pub(crate) fn of(net: &NetworkSnapshot) -> Self {
        Self {
            listening_ports: net.listening_ports.clone(),
            remotes: net.remotes.clone(),
            peers: net.peers.clone(),
            links: net.links.clone(),
        }
    }

    /// True when `net` has exactly this summary.
    pub(crate) fn matches(&self, net: &NetworkSnapshot) -> bool {
        self.listening_ports == net.listening_ports
            && self.remotes == net.remotes
            && self.peers == net.peers
            && self.links == net.links
    }

    /// Write the summary into `net`.
    pub(crate) fn apply(&self, net: &mut NetworkSnapshot) {
        net.listening_ports.clone_from(&self.listening_ports);
        net.remotes.clone_from(&self.remotes);
        net.peers.clone_from(&self.peers);
        net.links.clone_from(&self.links);
    }

    /// Estimated heap bytes.
    pub(crate) fn bytes(&self) -> usize {
        let text = |s: &String| s.len() + size_of::<String>();
        size_of::<Self>()
            + self.listening_ports.len() * 2
            + self.remotes.iter().map(text).sum::<usize>()
            + self.links.iter().map(text).sum::<usize>()
            + self
                .peers
                .iter()
                .map(|p| size_of::<NetPeer>() + p.host.len() + p.address.len())
                .sum::<usize>()
    }
}

fn listening(flow: &NetFlow) -> bool {
    flow.state == NetState::Listen || (flow.proto == NetProto::Udp && flow.remote.is_none())
}

/// The summary the sampler would build from these flows.
pub(crate) fn derive_legacy(flows: &[NetFlow]) -> Legacy {
    let ports: HashSet<u16> = flows
        .iter()
        .filter(|f| listening(f))
        .map(|f| f.local.port())
        .collect();
    let mut links: Vec<String> = Vec::new();
    for flow in flows {
        if let Some(link) = &flow.link
            && flow.remote.is_none()
            && !links.contains(link)
        {
            links.push(link.clone());
        }
    }
    Legacy {
        listening_ports: flows
            .iter()
            .filter(|f| listening(f))
            .map(|f| f.local.port())
            .collect(),
        remotes: flows
            .iter()
            .filter_map(|f| f.remote.map(|r| r.to_string()))
            .collect(),
        peers: flows
            .iter()
            .filter_map(|flow| {
                let remote = flow.remote?;
                let inbound = ports.contains(&flow.local.port());
                let address = remote.ip().to_string();
                Some(NetPeer {
                    inbound,
                    host: if flow.host.is_empty() {
                        address.clone()
                    } else {
                        flow.host.clone()
                    },
                    address,
                    port: if inbound {
                        flow.local.port()
                    } else {
                        remote.port()
                    },
                    local_port: flow.local.port(),
                    remote_port: remote.port(),
                    link: flow.link.clone(),
                })
            })
            .collect(),
        links,
    }
}

/// A hash of everything the derive-or-intern decision depends on: the
/// summary and the flows apart from their byte counts.
pub(crate) fn decision_hash(net: &NetworkSnapshot) -> u64 {
    let mut h = DefaultHasher::new();
    net.listening_ports.hash(&mut h);
    net.remotes.hash(&mut h);
    net.links.hash(&mut h);
    for peer in &net.peers {
        (peer.inbound, &peer.host, &peer.address, peer.port).hash(&mut h);
        (peer.local_port, peer.remote_port, &peer.link).hash(&mut h);
    }
    for flow in &net.flows {
        (flow.proto, flow.local, flow.remote, flow.state).hash(&mut h);
        (flow.inbound, &flow.host, &flow.link).hash(&mut h);
    }
    h.finish()
}

/// A hash of the summary alone, for interning by content.
pub(crate) fn content_hash(legacy: &Legacy) -> u64 {
    let mut h = DefaultHasher::new();
    legacy.listening_ports.hash(&mut h);
    legacy.remotes.hash(&mut h);
    legacy.links.hash(&mut h);
    for peer in &legacy.peers {
        (peer.inbound, &peer.host, &peer.address, peer.port).hash(&mut h);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::*;

    fn flow(local: &str, remote: Option<&str>, state: NetState, link: Option<&str>) -> NetFlow {
        NetFlow {
            proto: NetProto::Tcp,
            local: local.parse::<SocketAddr>().expect("addr"),
            remote: remote.map(|r| r.parse().expect("addr")),
            state,
            inbound: false,
            host: String::new(),
            rx_bytes: None,
            tx_bytes: None,
            link: link.map(str::to_owned),
        }
    }

    #[test]
    fn the_sampler_rules_give_back_listeners_peers_and_links() {
        let flows = [
            flow("0.0.0.0:5173", None, NetState::Listen, None),
            flow(
                "10.0.0.2:5173",
                Some("10.0.0.9:51000"),
                NetState::Established,
                None,
            ),
            flow(
                "10.0.0.2:52000",
                Some("[::1]:443"),
                NetState::Established,
                None,
            ),
            flow("0.0.0.0:0", None, NetState::Unknown, Some("utun3")),
            flow("0.0.0.0:0", None, NetState::Unknown, Some("utun3")),
        ];
        let legacy = derive_legacy(&flows);
        assert_eq!(legacy.listening_ports, [5173]);
        assert_eq!(legacy.remotes, ["10.0.0.9:51000", "[::1]:443"]);
        assert_eq!(legacy.links, ["utun3"]);
        let (inbound, outbound) = (&legacy.peers[0], &legacy.peers[1]);
        assert!(inbound.inbound && inbound.port == 5173 && inbound.remote_port == 51000);
        assert!(!outbound.inbound && outbound.port == 443 && outbound.address == "::1");
        let mut net = NetworkSnapshot {
            flows: flows.to_vec(),
            ..NetworkSnapshot::default()
        };
        legacy.apply(&mut net);
        assert!(derive_legacy(&net.flows).matches(&net));
        let before = decision_hash(&net);
        net.flows[1].rx_bytes = Some(99);
        assert_eq!(
            decision_hash(&net),
            before,
            "byte counts do not change the decision"
        );
        net.flows[1].state = NetState::CloseWait;
        assert_ne!(decision_hash(&net), before);
    }
}
