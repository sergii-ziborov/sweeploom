use sweeploom_core::NetState;

use super::tests::{at, feed, flow, key_of, net};
use super::*;

fn sample(history: &mut FlowHistory, secs: u64, rx: u64) {
    feed(
        history,
        secs,
        1,
        &net(vec![flow(443, NetState::Established, Some(rx))], true),
    );
}

#[test]
fn a_sampling_gap_is_not_folded_into_the_current_bucket() {
    let mut history = FlowHistory::default();
    sample(&mut history, 0, 1_000);
    sample(&mut history, 3, 2_000);
    // Fifteen minutes away from the screen, 2 GB moved meanwhile.
    sample(&mut history, 900, 2_000_000_000);
    sample(&mut history, 903, 2_000_001_000);
    let record = history.get(&key_of(443)).unwrap();
    assert_eq!(record.rx_total, Some(2_000_001_000));
    let since = history.covered_since().unwrap();
    assert!(since >= at(900), "coverage starts where sampling resumed");
    let (rx, _) = history.window_bytes(record, since).unwrap();
    assert_eq!(rx, 1_000, "only growth between live samples counts");
    assert_eq!(record.last_rate.map(|(rx, _)| rx.round()), Some(333.0));
}

#[test]
fn the_sample_after_a_gap_has_no_rate() {
    let mut history = FlowHistory::default();
    sample(&mut history, 0, 1_000);
    sample(&mut history, 900, 9_000);
    assert_eq!(history.get(&key_of(443)).unwrap().last_rate, None);
}
