//! The replay rebuilds what the live history holds, its results never share
//! an epoch, and checkpoints restore the exact state.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::SystemTime;

use sweeploom_core::{NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey};
use sweeploom_rewind::{CHECKPOINT_BYTES, FlowId, FlowStamp, NetReplay, NetSource, REPLAY_SPAN};

use super::super::tests::at;
use super::super::{FlowHistory, FlowKey, FlowRecord};
use super::FlowReplay;

fn key(pid: u32) -> ProcessKey {
    ProcessKey {
        pid,
        started_at_unix_ms: 7,
    }
}

fn tcp(local: u16, remote: Option<u16>, state: NetState, rx: u64) -> NetFlow {
    let addr = |port: u16| SocketAddr::from(([10, 0, 0, 2], port));
    NetFlow {
        proto: NetProto::Tcp,
        local: addr(local),
        remote: remote.map(|port| SocketAddr::from(([1, 2, 3, 4], port))),
        state,
        inbound: false,
        host: "example.com".to_owned(),
        rx_bytes: Some(rx),
        tx_bytes: Some(rx / 3),
        link: None,
    }
}

/// Three processes over `secs` one-second samples: a flow open all along, a
/// new 50-s flow every 20 s, and a listener from 100 s to 380 s.
fn samples(secs: u64) -> Vec<Vec<(ProcessKey, NetworkSnapshot)>> {
    (0..secs)
        .map(|t| {
            let net = |flows: Vec<NetFlow>| NetworkSnapshot {
                connections_available: true,
                byte_rate_available: true,
                flows,
                ..NetworkSnapshot::default()
            };
            let steady = vec![tcp(50_000, Some(443), NetState::Established, t * 1000)];
            let churn = (0..=t / 20)
                .filter(|n| t < n * 20 + 50)
                .map(|n| {
                    tcp(
                        51_000 + n as u16,
                        Some(80),
                        NetState::Established,
                        (t - n * 20) * 70,
                    )
                })
                .collect();
            let listen = if (100..380).contains(&t) {
                vec![tcp(5173, None, NetState::Listen, 0)]
            } else {
                Vec::new()
            };
            vec![
                (key(1), net(steady)),
                (key(2), net(churn)),
                (key(3), net(listen)),
            ]
        })
        .collect()
}

fn step(replay: &mut FlowReplay, secs: u64, sample: &[(ProcessKey, NetworkSnapshot)]) {
    let mut sources = sample.iter().map(|(key, net)| NetSource {
        key: *key,
        name: "node",
        net,
    });
    replay.step(at(secs), &mut sources);
}

/// What the timeline's lifetimes say: it saw every flow from its start, as
/// the live history did.
fn stamps(live: &FlowHistory) -> HashMap<FlowKey, FlowStamp> {
    let stamp = |r: &FlowRecord| FlowStamp {
        first_seen: r.first_seen,
        no: r.no,
        preexisting: r.preexisting,
    };
    live.iter().map(|r| (r.key, stamp(r))).collect()
}

fn stamp_of(stamps: &HashMap<FlowKey, FlowStamp>) -> impl Fn(&FlowId) -> Option<FlowStamp> + '_ {
    |id| {
        let key = FlowKey {
            owner: id.owner,
            proto: id.proto,
            local: id.local,
            remote: id.remote,
        };
        stamps.get(&key).copied()
    }
}

fn same_record(want: &FlowRecord, got: &FlowRecord, ticks: bool) -> bool {
    let tick = |r: &FlowRecord| -> Vec<(u32, u32, u32, NetState)> {
        r.ticks().map(|t| (t.bucket, t.rx, t.tx, t.state)).collect()
    };
    want.key == got.key
        && want.state == got.state
        && want.closed_at == got.closed_at
        && want.first_seen == got.first_seen
        && want.no == got.no
        && want.preexisting == got.preexisting
        && (!ticks || tick(want) == tick(got))
}

fn live_of(all: &[Vec<(ProcessKey, NetworkSnapshot)>]) -> FlowHistory {
    let mut live = FlowHistory::default();
    for (secs, sample) in all.iter().enumerate() {
        let sources = sample.iter().map(|(key, net)| super::super::Source {
            key: *key,
            name: "node",
            net,
        });
        live.ingest_at(at(secs as u64), sources);
    }
    live
}

/// Compare a replayed history with the live one at the newest moment.
fn assert_matches_live(live: &FlowHistory, got: &FlowHistory, newest: SystemTime) {
    let window_start = newest - REPLAY_SPAN;
    assert_eq!(got.counts(), live.counts());
    let keys: HashSet<FlowKey> = live.iter().map(|r| r.key).collect();
    assert_eq!(got.iter().map(|r| r.key).collect::<HashSet<_>>(), keys);
    for want in live.iter() {
        let record = got.get(&want.key).expect("replayed record");
        let ticks = want.first_seen >= window_start;
        assert!(same_record(want, record, ticks), "flow {}", want.no);
    }
}

#[test]
fn a_replay_of_the_last_300_s_matches_the_live_history_at_the_newest_moment() {
    let all = samples(400);
    let live = live_of(&all);
    let stamps = stamps(&live);
    let mut replay = FlowReplay::default();
    replay.start();
    for (secs, sample) in all.iter().enumerate().skip(99) {
        step(&mut replay, secs as u64, sample);
    }
    let got = replay.finish(&stamp_of(&stamps));
    assert_matches_live(&live, &got, at(399));
    assert_eq!(got.next_no(), live.next_no());
    assert!(
        got.get(&FlowKey {
            owner: key(3),
            proto: NetProto::Tcp,
            local: SocketAddr::from(([10, 0, 0, 2], 5173)),
            remote: None,
        })
        .is_some_and(|r| r.is_closed() && r.closed_at == Some(at(380)))
    );
}

#[test]
fn a_restored_checkpoint_goes_on_exactly_like_a_fresh_replay() {
    let all = samples(400);
    let stamps = stamps(&live_of(&all));
    let mut fresh = FlowReplay::default();
    fresh.start();
    for (secs, sample) in all.iter().enumerate().skip(99) {
        step(&mut fresh, secs as u64, sample);
    }
    let mut replay = FlowReplay::default();
    replay.start();
    for (secs, sample) in all.iter().enumerate().skip(99).take(200) {
        step(&mut replay, secs as u64, sample);
    }
    let (saved, bytes) = replay.checkpoint().expect("a checkpoint");
    assert_eq!(bytes, replay.bytes());
    assert!(bytes > 0 && bytes < CHECKPOINT_BYTES);
    // Wander off, then go back to the checkpoint and on to the same moment.
    for (secs, sample) in all.iter().enumerate().skip(299).take(30) {
        step(&mut replay, secs as u64, sample);
    }
    assert!(replay.restore(saved.as_ref()));
    assert!(!replay.restore(&5_u32));
    for (secs, sample) in all.iter().enumerate().skip(299) {
        step(&mut replay, secs as u64, sample);
    }
    let (a, b) = (
        fresh.finish(&stamp_of(&stamps)),
        replay.finish(&stamp_of(&stamps)),
    );
    assert_matches_live(&a, &b, at(399));
}

#[test]
fn every_replay_result_has_an_epoch_no_other_history_has() {
    let all = samples(60);
    let live = live_of(&all);
    let mut replay = FlowReplay::default();
    replay.start();
    let mut epochs = vec![live.epoch, live.clone().epoch];
    for (secs, sample) in all.iter().enumerate() {
        step(&mut replay, secs as u64, sample);
        let out = replay.finish(&|_| None);
        epochs.extend([out.epoch, out.clone().epoch]);
    }
    let (saved, _) = replay.checkpoint().expect("a checkpoint");
    assert!(replay.restore(saved.as_ref()));
    epochs.push(replay.finish(&|_| None).epoch);
    let distinct: HashSet<u32> = epochs.iter().copied().collect();
    assert_eq!(distinct.len(), epochs.len());
}

#[test]
fn a_full_size_history_is_too_big_to_checkpoint() {
    let flows: Vec<NetFlow> = (0..4096_u16)
        .map(|n| tcp(1024 + n, Some(443), NetState::Established, 0))
        .collect();
    let net = NetworkSnapshot {
        connections_available: true,
        flows,
        ..NetworkSnapshot::default()
    };
    let mut replay = FlowReplay::default();
    replay.start();
    step(&mut replay, 0, &[(key(1), net)]);
    assert!(replay.history.records.len() >= 4000);
    assert!(
        replay.bytes() > CHECKPOINT_BYTES,
        "the worker keeps no checkpoint of it"
    );
}
