//! Epochs never repeat, and a replay gives back what the live history holds.

use std::collections::HashSet;

use sweeploom_core::{NetState, ProcessKey};
use sweeploom_rewind::{FlowStamp, NetReplay, NetSource};

use super::tests::{at, feed, flow, key_of, net};
use super::{FlowHistory, FlowReplay};

fn one_flow() -> sweeploom_core::NetworkSnapshot {
    net(vec![flow(80, NetState::Established, Some(100))], true)
}

#[test]
fn a_clone_and_its_original_never_share_an_epoch() {
    let mut original = FlowHistory::default();
    feed(&mut original, 0, 1, &one_flow());
    let mut copy = original.clone();
    let before = [original.epoch, copy.epoch];
    feed(&mut original, 1, 1, &one_flow());
    feed(&mut copy, 1, 1, &one_flow());
    let all = [before[0], before[1], original.epoch, copy.epoch];
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), 4);
    assert_ne!(FlowHistory::default().epoch, FlowHistory::default().epoch);
}

#[test]
fn a_clone_holds_the_same_flows() {
    let mut original = FlowHistory::default();
    feed(&mut original, 0, 1, &one_flow());
    let copy = original.clone();
    assert_eq!(copy.counts(), original.counts());
    assert_eq!(copy.next_no(), original.next_no());
    let (a, b) = (original.get(&key_of(80)), copy.get(&key_of(80)));
    assert_eq!(a.map(|r| r.no), b.map(|r| r.no));
}

fn step(replay: &mut FlowReplay, secs: u64, net: &sweeploom_core::NetworkSnapshot) {
    let key = ProcessKey {
        pid: 1,
        started_at_unix_ms: 1,
    };
    let mut once = std::iter::once(NetSource {
        key,
        name: "node",
        net,
    });
    replay.step(at(secs), &mut once);
}

#[test]
fn a_replay_equals_the_live_history_for_flows_first_seen_inside_it() {
    let mut live = FlowHistory::default();
    let mut replay = FlowReplay::default();
    replay.start();
    for secs in 0..6 {
        let sample = one_flow();
        feed(&mut live, secs, 1, &sample);
        step(&mut replay, secs, &sample);
    }
    let result = replay.finish(&|_| None);
    assert_eq!(result.counts(), live.counts());
    let (want, got) = (live.get(&key_of(80)), result.get(&key_of(80)));
    let (want, got) = (want.expect("live"), got.expect("replayed"));
    assert_eq!(
        (got.no, got.state, got.first_seen),
        (want.no, want.state, want.first_seen)
    );
    assert_eq!(got.rx_total, want.rx_total);
    assert_eq!(got.ticks().count(), want.ticks().count());
    assert_ne!(result.epoch, live.epoch);
}

#[test]
fn finish_restamps_from_the_timeline_and_takes_a_fresh_epoch() {
    let mut replay = FlowReplay::default();
    replay.start();
    step(&mut replay, 5, &one_flow());
    let plain = replay.finish(&|_| None);
    let stamped = replay.finish(&|_| {
        Some(FlowStamp {
            first_seen: at(0),
            no: 41,
            preexisting: true,
        })
    });
    let record = stamped.get(&key_of(80)).expect("flow");
    assert_eq!(
        (record.no, record.first_seen, record.preexisting),
        (41, at(0), true)
    );
    assert_eq!(stamped.next_no(), 42);
    assert_ne!(stamped.epoch, plain.epoch);
}
