use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::clock::{Heartbeat, ago, hms_with, minus};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn ages_read_in_seconds_minutes_and_hours() {
    assert_eq!(ago(secs(45)), "45 s");
    assert_eq!(ago(secs(134)), "2 m 14 s");
    assert_eq!(ago(secs(3780)), "1 h 03 m");
    assert_eq!(ago(secs(0)), "0 s");
}

#[test]
fn the_readout_counts_back_from_now() {
    assert_eq!(minus(secs(134)), "\u{2212}2:14");
    assert_eq!(minus(secs(3792)), "\u{2212}1:03:12");
}

#[test]
fn local_time_uses_the_given_offset() {
    let noon_utc = UNIX_EPOCH + secs(12 * 3600 + 5 * 60 + 9);
    assert_eq!(hms_with(noon_utc, 0), "12:05:09");
    assert_eq!(hms_with(noon_utc, 2 * 3600), "14:05:09");
    assert_eq!(hms_with(noon_utc, -13 * 3600), "23:05:09");
}

#[test]
fn a_gap_of_121_seconds_is_a_stall_and_119_is_not() {
    let start = SystemTime::now();
    let mut beat = Heartbeat::default();
    assert!(!beat.beat(start), "the first frame has nothing to compare");
    assert!(!beat.beat(start + secs(119)));
    assert!(beat.beat(start + secs(119 + 121)));
    beat.reset();
    assert!(
        !beat.beat(start + secs(10_000)),
        "a reset forgets the last frame"
    );
    assert!(!beat.beat(start), "a clock set back is not a stall");
}
