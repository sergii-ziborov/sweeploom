//! Direction of an established socket: dialed out, or accepted on a listen port.

use std::collections::HashSet;

use sweeploom_core::NetPeer;

use super::Endpoint;
use super::names;

/// Raw peers, then a display name when one is already known.
pub(super) fn attach(endpoints: &[Endpoint]) -> Vec<NetPeer> {
    classify(endpoints)
        .into_iter()
        .map(|mut peer| {
            peer.host = names::present(&peer.address);
            peer
        })
        .collect()
}

/// Inbound when the local port is one this process is listening on.
fn classify(endpoints: &[Endpoint]) -> Vec<NetPeer> {
    let listening: HashSet<u16> = endpoints
        .iter()
        .filter(|item| item.listening)
        .map(|item| item.local_port)
        .collect();
    endpoints
        .iter()
        .filter_map(|item| peer_of(item, &listening))
        .collect()
}

fn peer_of(endpoint: &Endpoint, listening: &HashSet<u16>) -> Option<NetPeer> {
    let remote = endpoint.remote.as_deref()?;
    let (address, remote_port) = split_remote(remote)?;
    let inbound = listening.contains(&endpoint.local_port);
    Some(NetPeer {
        inbound,
        host: address.clone(),
        address,
        port: if inbound {
            endpoint.local_port
        } else {
            remote_port
        },
        local_port: endpoint.local_port,
        remote_port,
        link: endpoint.link.clone(),
    })
}

fn split_remote(remote: &str) -> Option<(String, u16)> {
    if let Some(rest) = remote.strip_prefix('[') {
        let (host, port) = rest.split_once("]:")?;
        return Some((host.to_owned(), port.parse().ok()?));
    }
    let (host, port) = remote.rsplit_once(':')?;
    let port = port.parse().ok()?;
    if host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err() {
        return None;
    }
    Some((host.to_owned(), port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweeploom_core::{NetProto, NetState};

    fn tcp(local: &str, remote: Option<&str>, state: NetState, link: Option<&str>) -> Endpoint {
        Endpoint::new(
            NetProto::Tcp,
            local.parse().unwrap(),
            remote.map(|item| item.parse().unwrap()),
            state,
            link.map(str::to_owned),
        )
    }

    #[test]
    fn accepted_socket_is_inbound_and_a_dial_is_outbound() {
        let peers = classify(&[
            tcp("0.0.0.0:8795", None, NetState::Listen, None),
            tcp(
                "10.0.0.2:8795",
                Some("1.2.3.4:51000"),
                NetState::Established,
                None,
            ),
            tcp(
                "[2001:db8::2]:54000",
                Some("[2001:db8::1]:443"),
                NetState::Established,
                Some("Wi-Fi (en0)"),
            ),
        ]);
        assert!(
            peers
                .iter()
                .any(|peer| { peer.inbound && peer.port == 8795 && peer.address == "1.2.3.4" })
        );
        assert!(peers.iter().any(|peer| {
            !peer.inbound
                && peer.port == 443
                && peer.local_port == 54000
                && peer.remote_port == 443
                && peer.address == "2001:db8::1"
                && peer.link.as_deref() == Some("Wi-Fi (en0)")
        }));
        assert!(
            peers.iter().any(|peer| {
                peer.inbound && peer.local_port == 8795 && peer.remote_port == 51000
            })
        );
    }

    #[test]
    fn loopback_is_this_computer_without_a_lookup() {
        let peers = attach(&[tcp(
            "127.0.0.1:40000",
            Some("127.0.0.1:443"),
            NetState::Established,
            None,
        )]);
        assert_eq!(peers[0].host, names::LOOPBACK);
        assert_eq!(peers[0].address, "127.0.0.1");
        assert!(!peers[0].inbound);
    }
}
