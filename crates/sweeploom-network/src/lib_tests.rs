use super::*;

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
fn capability_is_explicit() {
    let capability = current_capability();
    assert!(!capability.byte_rates);
    let live = cfg!(any(target_os = "linux", windows, target_os = "macos"));
    assert_eq!(capability.connections, live);
}

#[test]
fn missing_bytes_are_not_claimed() {
    let snap = snapshot_from(&[], None, None, false);
    assert!(!snap.byte_rate_available);
    assert_eq!(snap.observed_rx_bytes, 0);
    assert!(snap.flows.is_empty());
}

#[test]
fn side_links_skip_a_peer_and_repeat_names_once() {
    let snap = snapshot_from(
        &[
            tcp(
                "10.0.0.2:54000",
                Some("1.2.3.4:443"),
                NetState::Established,
                Some("Wi-Fi (en0)"),
            ),
            Endpoint::link_only("Bluetooth (com.apple.bluetooth)".to_owned()),
            Endpoint::link_only("Bluetooth (com.apple.bluetooth)".to_owned()),
        ],
        None,
        None,
        false,
    );
    assert_eq!(
        snap.links,
        vec!["Bluetooth (com.apple.bluetooth)".to_owned()]
    );
    assert_eq!(snap.peers[0].link.as_deref(), Some("Wi-Fi (en0)"));
    assert_eq!(snap.peers[0].local_port, 54000);
    assert_eq!(snap.peers[0].remote_port, 443);
}

#[test]
fn snapshot_from_fills_flows_and_keeps_old_fields() {
    let endpoints = [
        tcp("0.0.0.0:8080", None, NetState::Listen, None),
        tcp(
            "10.0.0.2:51000",
            Some("1.2.3.4:443"),
            NetState::Established,
            None,
        ),
        tcp(
            "10.0.0.2:51001",
            Some("1.2.3.4:443"),
            NetState::TimeWait,
            None,
        ),
        Endpoint::new(
            NetProto::Udp,
            "0.0.0.0:5353".parse().unwrap(),
            None,
            NetState::Bound,
            None,
        ),
    ];
    let mut per_conn = HashMap::new();
    per_conn.insert(
        flows::conn_key(
            "10.0.0.2:51000".parse().unwrap(),
            "1.2.3.4:443".parse().unwrap(),
        ),
        (100, 200),
    );
    let snap = snapshot_from(&endpoints, Some((5, 6)), Some(&per_conn), false);
    assert_eq!(snap.flows.len(), 4);
    assert_eq!(snap.flows[1].state, NetState::Established);
    assert_eq!(snap.flows[1].rx_bytes, Some(100));
    assert_eq!(snap.flows[2].state, NetState::TimeWait);
    assert_eq!(snap.flows[3].proto, NetProto::Udp);
    assert!(!snap.flows_truncated);
    assert_eq!(snap.listening_ports, vec![8080, 5353]);
    assert_eq!(snap.remotes.len(), 2);
    assert_eq!(snap.observed_rx_bytes, 5);
    assert!(snapshot_from(&endpoints, None, None, true).flows_truncated);
}

#[test]
fn flows_truncated_is_set_at_the_cap() {
    let endpoints: Vec<Endpoint> = (0..flows::MAX_FLOWS_PER_PID + 5)
        .map(|index| {
            let local = format!("10.0.0.2:{}", 10_000 + index);
            tcp(&local, Some("1.2.3.4:443"), NetState::Established, None)
        })
        .collect();
    let snap = snapshot_from(&endpoints, None, None, false);
    assert!(snap.flows_truncated);
    assert_eq!(snap.flows.len(), flows::MAX_FLOWS_PER_PID);
}

#[test]
fn zero_remote_is_no_remote() {
    let endpoint = tcp("0.0.0.0:80", Some("0.0.0.0:0"), NetState::Closed, None);
    assert_eq!(endpoint.remote_addr, None);
    assert!(!endpoint.listening);
}

#[test]
fn owner_of_names_known_ranges_and_nothing_else() {
    let apple: IpAddr = "17.0.0.1".parse().unwrap();
    let test_net: IpAddr = "203.0.113.5".parse().unwrap();
    assert_eq!(owner_of(apple), Some("Apple"));
    assert_eq!(owner_of(test_net), None);
}
