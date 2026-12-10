use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::{NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey};

use super::*;

impl FlowHistory {
    fn len(&self) -> usize {
        self.records.len()
    }
}

fn owner(pid: u32) -> ProcessKey {
    ProcessKey {
        pid,
        started_at_unix_ms: 1,
    }
}

pub(super) fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000 + secs)
}

pub(super) fn flow(port: u16, state: NetState, rx: Option<u64>) -> NetFlow {
    NetFlow {
        proto: NetProto::Tcp,
        local: "10.0.0.2:50000".parse().unwrap(),
        remote: Some(format!("1.2.3.4:{port}").parse().unwrap()),
        state,
        inbound: false,
        host: "example.com".to_owned(),
        rx_bytes: rx,
        tx_bytes: rx.map(|v| v / 2),
        link: None,
    }
}

pub(super) fn net(flows: Vec<NetFlow>, bytes: bool) -> NetworkSnapshot {
    NetworkSnapshot {
        connections_available: true,
        byte_rate_available: bytes,
        flows,
        ..NetworkSnapshot::default()
    }
}

pub(super) fn feed(history: &mut FlowHistory, secs: u64, pid: u32, net: &NetworkSnapshot) {
    let source = Source {
        key: owner(pid),
        name: "node",
        net,
    };
    history.ingest_at(at(secs), std::iter::once(source));
}

pub(super) fn key_of(port: u16) -> FlowKey {
    let template = flow(port, NetState::Established, None);
    FlowKey {
        owner: owner(1),
        proto: template.proto,
        local: template.local,
        remote: template.remote,
    }
}

#[test]
fn numbers_are_monotonic_and_never_reused() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    feed(&mut history, 1, 1, &net(vec![], false));
    feed(
        &mut history,
        2,
        1,
        &net(vec![flow(80, NetState::Established, None)], false),
    );
    assert_eq!(history.get(&key_of(443)).map(|r| r.no), Some(1));
    assert_eq!(history.get(&key_of(80)).map(|r| r.no), Some(2));
    assert_eq!(history.next_no(), 3);
    assert!(history.get(&key_of(443)).unwrap().is_closed());
}

#[test]
fn only_the_first_ingest_marks_preexisting() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    feed(
        &mut history,
        1,
        1,
        &net(
            vec![
                flow(443, NetState::Established, None),
                flow(80, NetState::Established, None),
            ],
            false,
        ),
    );
    assert!(history.get(&key_of(443)).unwrap().preexisting);
    assert!(!history.get(&key_of(80)).unwrap().preexisting);
}

#[test]
fn a_counter_reset_adds_nothing() {
    let mut history = FlowHistory::default();
    for (t, rx) in [(0, 100), (1, 600), (2, 50), (3, 250)] {
        feed(
            &mut history,
            t,
            1,
            &net(vec![flow(443, NetState::Established, Some(rx))], true),
        );
    }
    let record = history.get(&key_of(443)).unwrap();
    let (rx, _) = history.window_bytes(record, at(0)).unwrap();
    // 100 -> 600 adds 500, 600 -> 50 is a reset (0), 50 -> 250 adds 200.
    assert_eq!(rx, 700);
    assert_eq!(record.rx_total, Some(250));
}

#[test]
fn bytes_unavailable_means_no_window_bytes() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    feed(
        &mut history,
        1,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    let record = history.get(&key_of(443)).unwrap();
    assert!(!history.bytes_available());
    assert_eq!(history.window_bytes(record, at(0)), None);
}

#[test]
fn window_sum_follows_the_buckets() {
    let mut history = FlowHistory::default();
    let mut total = 0;
    for t in 0..40 {
        total += 1000;
        feed(
            &mut history,
            t * 5,
            1,
            &net(vec![flow(443, NetState::Established, Some(total))], true),
        );
    }
    let record = history.get(&key_of(443)).unwrap();
    let (all, _) = history.window_bytes(record, at(0)).unwrap();
    assert_eq!(all, 39_000);
    // Only the last ten buckets: samples 30..40 hold 1000 each.
    let (recent, _) = history.window_bytes(record, at(150)).unwrap();
    assert_eq!(recent, 10_000);
}

#[test]
fn a_flow_closed_four_minutes_ago_still_counts() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    for t in 1..=250 {
        feed(&mut history, t, 1, &net(vec![], false));
    }
    let record = history.get(&key_of(443)).expect("kept for five minutes");
    assert!(record.is_closed());
    assert_eq!(record.state, NetState::Closed);
    assert!(history.covered_since().unwrap() <= at(1));
}

#[test]
fn closed_records_leave_after_the_window() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    feed(&mut history, 1, 1, &net(vec![], false));
    feed(&mut history, 300, 1, &net(vec![], false));
    assert!(history.get(&key_of(443)).is_some());
    feed(&mut history, 303, 1, &net(vec![], false));
    assert!(history.get(&key_of(443)).is_none());
    assert_eq!(history.len(), 0);
}

#[test]
fn the_cap_drops_closed_records_first_and_moves_the_covered_span() {
    let mut history = FlowHistory::default();
    let many: Vec<NetFlow> = (1..=100)
        .map(|port| flow(port, NetState::Established, None))
        .collect();
    feed(&mut history, 0, 1, &net(many, false));
    feed(&mut history, 10, 1, &net(vec![], false));
    // 4,100 distinct open flows from another process, fed in one sample.
    let open: Vec<NetFlow> = (0..4100_u32)
        .map(|index| {
            let mut item = flow(443, NetState::Established, None);
            item.local = format!(
                "10.0.{}.{}:{}",
                index / 250,
                index % 250,
                40000 + index % 1000
            )
            .parse()
            .unwrap();
            item
        })
        .collect();
    let first = net(vec![], false);
    let second = net(open, false);
    history.ingest_at(
        at(20),
        [
            Source {
                key: owner(1),
                name: "node",
                net: &first,
            },
            Source {
                key: owner(2),
                name: "curl",
                net: &second,
            },
        ]
        .into_iter(),
    );
    assert_eq!(history.len(), MAX_RECORDS);
    let owners: HashSet<ProcessKey> = [owner(1)].into_iter().collect();
    assert!(
        history.iter_scope(&owners).count() < 100,
        "closed records went first"
    );
    assert!(history.covered_since().unwrap() >= at(10));
}

#[test]
fn a_process_whose_sockets_were_not_read_keeps_its_flows() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        1,
        &net(vec![flow(443, NetState::Established, None)], false),
    );
    let unread = NetworkSnapshot::default();
    feed(&mut history, 1, 1, &unread);
    assert!(!history.get(&key_of(443)).unwrap().is_closed());
}

#[test]
fn listening_and_bound_sockets_are_kept_but_bare_rows_are_not() {
    let mut history = FlowHistory::default();
    let mut listen = flow(0, NetState::Listen, None);
    listen.remote = None;
    let mut junk = flow(0, NetState::Unknown, None);
    junk.remote = None;
    feed(&mut history, 0, 1, &net(vec![listen, junk], false));
    assert_eq!(history.len(), 1);
}

#[test]
fn pid_zero_rows_are_skipped() {
    let mut history = FlowHistory::default();
    feed(
        &mut history,
        0,
        0,
        &net(vec![flow(443, NetState::TimeWait, None)], false),
    );
    assert_eq!(history.len(), 0);
}
