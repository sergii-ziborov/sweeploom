//! Listening sockets and last activity: what the default Flows view hides, how
//! the empty table says so, how a listener is reached, and how long a flow's
//! last traffic is remembered.

use std::net::SocketAddr;
use std::time::{Duration, UNIX_EPOCH};

use eframe::egui::{Event, Key, Modifiers};
use sweeploom_core::{NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey};

use super::ctx::NetCtx;
use super::flow_history::{FlowHistory, Source};
use super::flow_last::{self, LastKind};
use super::flow_rows::{FlowSort, Query, build};
use super::map_click_tests::Window;
use crate::top_tabs::NetView;

const OWNER: ProcessKey = ProcessKey {
    pid: 77,
    started_at_unix_ms: 1_700_000_000_000,
};

fn flow(proto: NetProto, local: &str, remote: Option<&str>, state: NetState) -> NetFlow {
    NetFlow {
        proto,
        local: local.parse::<SocketAddr>().expect("local"),
        remote: remote.map(|text| text.parse().expect("remote")),
        state,
        inbound: false,
        host: String::new(),
        rx_bytes: None,
        tx_bytes: None,
        link: None,
    }
}

/// One sample of one process, `secs` after the epoch of the test.
fn ingest(history: &mut FlowHistory, secs: u64, flows: Vec<NetFlow>, bytes: bool) {
    let net = NetworkSnapshot {
        connections_available: true,
        byte_rate_available: bytes,
        flows,
        ..NetworkSnapshot::default()
    };
    let source = Source {
        key: OWNER,
        name: "quic.exe",
        net: &net,
    };
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs);
    history.ingest_at(at, std::iter::once(source));
}

fn query(filter: &str, listeners: bool) -> Query {
    Query {
        filter: filter.to_owned(),
        loopback: true,
        closed: true,
        listeners,
        sort: FlowSort::default(),
    }
}

/// What Windows reports: a listener, a mDNS socket, a QUIC client socket with
/// no remote address, and one connection.
fn windows_like() -> FlowHistory {
    let mut history = FlowHistory::default();
    let flows = vec![
        flow(NetProto::Tcp, "0.0.0.0:3000", None, NetState::Listen),
        flow(NetProto::Udp, "0.0.0.0:5353", None, NetState::Bound),
        flow(NetProto::Udp, "0.0.0.0:51234", None, NetState::Bound),
        flow(
            NetProto::Tcp,
            "10.0.0.2:50000",
            Some("1.2.3.4:443"),
            NetState::Established,
        ),
    ];
    ingest(&mut history, 0, flows, false);
    history
}

#[test]
fn an_unconnected_udp_client_socket_is_a_flow_not_a_listener() {
    let history = windows_like();
    let net = NetCtx::new(&history, None, None);
    let hidden = build(&net, &query("", false));
    let ports: Vec<u16> = hidden.rows.iter().map(|row| row.local_port).collect();
    assert!(ports.contains(&51234), "the QUIC socket stays: {ports:?}");
    assert!(ports.contains(&50000));
    assert!(
        !ports.contains(&3000) && !ports.contains(&5353),
        "{ports:?}"
    );
    assert_eq!(hidden.summary.listening, 2);
    assert_eq!(hidden.summary.open, 2);
    assert_eq!(history.counts(), (2, 2));
}

#[test]
fn hidden_listeners_that_match_the_filter_are_counted_when_nothing_else_shows() {
    let history = windows_like();
    let net = NetCtx::new(&history, None, None);
    let set = build(&net, &query("port:3000", false));
    assert!(set.rows.is_empty());
    assert_eq!(set.hidden_listeners, 1);
    assert_eq!(build(&net, &query("nothing", false)).hidden_listeners, 0);
    let shown = build(&net, &query("port:3000", true));
    assert_eq!((shown.rows.len(), shown.hidden_listeners), (1, 0));
}

#[test]
fn the_empty_table_names_the_listener_the_filter_found() {
    let mut window = Window::on(NetView::Flows);
    window.app.net.ui.filter = "port:9229".to_owned();
    window.frame(Vec::new(), Modifiers::NONE);
    let text = window.frame(Vec::new(), Modifiers::NONE);
    assert!(text.contains("1 listening socket matches"), "{text}");
    assert!(text.contains("Show listeners"), "{text}");
    assert!(text.contains("Listening tab"), "{text}");
    assert!(!text.contains("No flows match"), "{text}");
}

fn press(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_listening_row_with_no_connections_opens_a_table_that_contains_it() {
    let mut window = Window::on(NetView::Listening);
    window.frame(vec![press(Key::ArrowDown)], Modifiers::NONE);
    window.frame(vec![press(Key::ArrowDown)], Modifiers::NONE);
    window.frame(vec![press(Key::Enter)], Modifiers::NONE);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(window.app.inspect.is_open(), "Enter opens the process");
    let state = window.app.inspect.net().expect("network state").clone();
    assert!(state.filter.starts_with("port:"), "{}", state.filter);
    assert!(state.listeners, "the listener row is not filtered out");
    let net = NetCtx::new(&window.app.net.flows, None, None);
    let set = build(
        &net,
        &Query {
            filter: state.filter,
            loopback: state.loopback,
            closed: state.closed,
            listeners: state.listeners,
            sort: state.sort,
        },
    );
    assert!(set.rows.iter().any(|row| row.key.remote.is_none()));
}

#[test]
fn traffic_older_than_the_buckets_still_counts_as_the_last_traffic() {
    let mut history = FlowHistory::default();
    let counted = |rx: u64| {
        let mut busy = flow(
            NetProto::Tcp,
            "10.0.0.2:50000",
            Some("1.2.3.4:443"),
            NetState::Established,
        );
        busy.rx_bytes = Some(rx);
        busy.tx_bytes = Some(0);
        let mut quiet = flow(
            NetProto::Tcp,
            "10.0.0.2:50001",
            Some("1.2.3.5:443"),
            NetState::Established,
        );
        quiet.rx_bytes = Some(0);
        quiet.tx_bytes = Some(0);
        vec![busy, quiet]
    };
    ingest(&mut history, 0, counted(0), true);
    ingest(&mut history, 5, counted(4_000_000), true);
    // Seven minutes of silence: the 64 buckets (320 s) no longer reach back.
    for step in 2..=85 {
        ingest(&mut history, step * 5, counted(4_000_000), true);
    }
    let net = NetCtx::new(&history, None, None);
    let set = build(&net, &query("", true));
    let find = |port: u16| set.rows.iter().find(|row| row.local_port == port).unwrap();
    let busy = find(50000);
    assert_eq!(busy.last.kind, LastKind::Traffic, "not Idle");
    assert_eq!(
        busy.last.at,
        UNIX_EPOCH + Duration::from_secs(1_800_000_005)
    );
    assert_eq!(find(50001).last.kind, LastKind::Idle);
    let tip = flow_last::tip(&find(50001).last, find(50001).first_seen, false);
    assert!(tip.contains("since SweepLoom started watching"), "{tip}");
}
