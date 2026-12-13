//! Baselines: log space, buckets, winsorizing and the drift cap.

use std::time::{Duration, UNIX_EPOCH};

use super::*;

const MIN: u64 = 60_000;

#[test]
fn log_space_round_trips_and_slots_follow_local_time() {
    let s = scale(20.0);
    assert!((s - 2.0).abs() < 1e-6);
    for x in [0.0_f32, 1.0, 20.0, 182.0] {
        assert!((x_of(y_of(x, s), s) - x).abs() < x.max(1.0) * 1e-4);
    }
    let noon_utc = UNIX_EPOCH + Duration::from_secs(20_000 * 86_400 + 12 * 3600);
    assert_eq!(slot(noon_utc, 0), 3);
    assert_eq!(slot(noon_utc, 2 * 3600), 3);
    assert_eq!(slot(noon_utc, -9 * 3600), 0);
    assert_eq!(slot(noon_utc, 12 * 3600), 0);
}

#[test]
fn a_bucket_is_used_once_ready_else_the_whole_day_else_learning() {
    let mut base = MetricBase::default();
    assert!(pick(&base, 2).is_none());
    for n in 0..READY_ALL {
        learn(
            &mut base,
            if n < 70 { 1 } else { 4 },
            1.0,
            u64::from(n) * MIN,
        );
    }
    assert_eq!(base[ALL].n, READY_ALL);
    assert_eq!(pick(&base, 1).map(|b| b.n), Some(70), "slot 1 is ready");
    assert_eq!(
        pick(&base, 4).map(|b| b.n),
        Some(READY_ALL),
        "slot 4 falls back"
    );
    let mut young = MetricBase::default();
    for n in 0..59 {
        learn(&mut young, 2, 1.0, n * MIN);
    }
    assert!(pick(&young, 2).is_none(), "59 points are still learning");
}

#[test]
fn the_mean_follows_the_data_and_outliers_are_winsorized() {
    let mut bucket = Bucket::default();
    for n in 0..200 {
        bucket.update(if n % 2 == 0 { 1.0 } else { 1.2 }, n * MIN);
    }
    assert!((bucket.mu - 1.1).abs() < 0.02, "mu {}", bucket.mu);
    assert!(bucket.sd() >= MIN_SD);
    let before = bucket.mu;
    bucket.update(50.0, 201 * MIN);
    assert!(
        bucket.mu - before < 3.0 * bucket.sd() / 200.0 + 1e-3,
        "one outlier barely moves it"
    );
}

#[test]
fn the_drift_cap_limits_a_slow_ramp_to_ln2_a_day() {
    let mut bucket = Bucket::default();
    for n in 0..100 {
        bucket.update(1.0, n * MIN);
    }
    // A ramp of +4 in log space within six hours: the mean may rise by ln 2 at most.
    for n in 0..720_u64 {
        let y = 1.0 + 4.0 * n as f32 / 720.0;
        bucket.update(y, (100 + n / 2) * MIN);
    }
    assert!(
        bucket.mu <= 1.0 + std::f32::consts::LN_2 + 1e-3,
        "mu {}",
        bucket.mu
    );
    // A day later it may rise again.
    for n in 0..400_u64 {
        bucket.update(5.0, 25 * 60 * MIN + n * MIN);
    }
    assert!(
        bucket.mu > 1.0 + std::f32::consts::LN_2 + 0.1,
        "mu {}",
        bucket.mu
    );
}

#[test]
fn a_ramp_held_just_under_the_line_cannot_widen_the_spread() {
    let mut bucket = Bucket::default();
    for n in 0..2100_u64 {
        bucket.update(if n % 2 == 0 { 0.9 } else { 1.1 }, n * MIN / 20);
    }
    let start = (bucket.mu, bucket.sd());
    let typical = x_of(start.0, 1.0);
    // Every point sits at the winsor edge: 2000 points of 30 s, all within the first day.
    for n in 0..2000_u64 {
        let y = bucket.mu + 3.0 * bucket.sd();
        bucket.update(y, 2100 * MIN / 20 + n * MIN / 2);
    }
    assert!(bucket.sd() <= 2.0 * start.1 + 1e-4, "sd {}", bucket.sd());
    let line = x_of(bucket.mu + 4.0 * bucket.sd(), 1.0);
    assert!(line < 25.0 * typical, "line {line} typical {typical}");
}

#[test]
fn bad_numbers_on_disk_are_cleaned_and_the_cap_keeps_the_newest() {
    let b: Bucket = serde_json::from_str("[3, 1.0, -1.0, 2.0, 7]").unwrap();
    assert_eq!(
        (b.n, b.var, b.day_mu, b.day_ms, b.day_var),
        (3, 0.0, 2.0, 7, 0.0),
        "an older file without day_var still loads"
    );
    let b = Bucket::from(Raw::Now(3, f32::NAN, -1.0, f32::INFINITY, 7, f32::NAN));
    assert_eq!(
        (b.n, b.mu, b.var, b.day_mu, b.day_ms, b.day_var),
        (3, 0.0, 0.0, 0.0, 7, 0.0)
    );
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Bucket>(&text).unwrap(), b);
    let mut bases = Bases::default();
    for n in 0..10_u64 {
        bases.get_mut(&format!("app{n}"), Metric::Write, n);
    }
    bases.cap(4);
    assert_eq!(bases.map.len(), 4);
    assert!(
        bases.get("app9", Metric::Write).is_some() && bases.get("app0", Metric::Write).is_none()
    );
    bases.forget("app9");
    assert!(bases.get("app9", Metric::Write).is_none());
}
