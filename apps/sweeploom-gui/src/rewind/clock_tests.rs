use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// Both clocks at `n` seconds after `start`, as a frame sees them.
fn at(start: (SystemTime, Instant), n: u64) -> (SystemTime, Instant) {
    (start.0 + secs(n), start.1 + secs(n))
}

fn beat_at(beat: &mut Heartbeat, frame: (SystemTime, Instant), away: bool) -> bool {
    beat.beat_at(frame.0, frame.1, away)
}

#[test]
fn ten_minutes_of_minimized_silence_is_no_stall_and_the_restore_frame_neither() {
    let start = (SystemTime::now(), Instant::now());
    let mut beat = Heartbeat::default();
    assert!(!beat_at(&mut beat, start, false));
    // Few frames while minimized, the machine awake: never a stall.
    assert!(!beat_at(&mut beat, at(start, 60), true));
    assert!(!beat_at(&mut beat, at(start, 600), true));
    // The first frame after the restore sits next to a minimized one.
    assert!(!beat_at(&mut beat, at(start, 601), false));
    assert!(!beat_at(&mut beat, at(start, 603), false));
}

#[test]
fn a_restore_without_any_frame_while_minimized_is_forgotten_by_a_reset() {
    let start = (SystemTime::now(), Instant::now());
    let mut beat = Heartbeat::default();
    beat_at(&mut beat, start, false);
    beat.reset();
    assert!(!beat_at(&mut beat, at(start, 600), false));
}

#[test]
fn a_sleep_while_minimized_is_still_a_stall() {
    let start = (SystemTime::now(), Instant::now());
    let mut beat = Heartbeat::default();
    assert!(!beat_at(&mut beat, start, true));
    // The wall clock jumped an hour, the monotonic clock only two seconds.
    let woke = (start.0 + secs(3600), start.1 + secs(2));
    assert!(beat_at(&mut beat, woke, true), "a minimized frame sees it");

    // Or the first frame seen is the restore.
    let mut beat = Heartbeat::default();
    assert!(!beat_at(&mut beat, start, true));
    assert!(beat_at(&mut beat, woke, false), "so does the restore frame");
    assert!(!beat_at(&mut beat, at(woke, 2), false), "once");
}

#[test]
fn visible_silence_longer_than_the_limit_is_still_a_stall() {
    let start = (SystemTime::now(), Instant::now());
    let mut beat = Heartbeat::default();
    assert!(!beat_at(&mut beat, start, false));
    assert!(
        !beat_at(&mut beat, at(start, 120), false),
        "120 s is the limit"
    );
    assert!(beat_at(&mut beat, at(start, 120 + 121), false));
    // The same silence while away is not, when the machine stayed awake.
    assert!(!beat_at(&mut beat, at(start, 240), false));
    assert!(!beat_at(&mut beat, at(start, 240 + 500), true));
    assert!(!beat_at(&mut beat, at(start, 240 + 501), false));
}
