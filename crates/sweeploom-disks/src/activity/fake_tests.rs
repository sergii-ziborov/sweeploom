use sweeploom_history::ringfile::Record;

use super::*;
use crate::activity::rates;

fn busy_in(tiered: &Tiered<DiskPoint>, keep: impl Fn(u32) -> bool) -> f64 {
    let hours: Vec<f64> = tiered
        .hour
        .iter()
        .filter(|p| keep(p.at))
        .map(|p| f64::from(p.busy_permille))
        .collect();
    hours.iter().sum::<f64>() / hours.len().max(1) as f64
}

#[test]
fn the_history_has_the_documented_depth() {
    let history = fake_history();
    assert_eq!(history.len(), 2);
    for (key, tiered) in &history {
        assert!(!key.is_empty());
        assert_eq!(tiered.hour.len(), 672, "28 days of hours");
        assert_eq!(tiered.minute.len(), 1440, "24 h of minutes");
        assert_eq!(tiered.fast.len(), 120, "120 s of live points");
        assert!(
            tiered
                .hour
                .iter()
                .all(|p| p.secs == 3600 || p.secs == 0 || p.secs < 3600)
        );
    }
    assert_eq!(history[0].0, crate::fake_data::disk0().id.unique);
}

#[test]
fn the_system_disk_is_busy_on_weekday_working_hours_and_the_hdd_backs_up_at_two() {
    let history = fake_history();
    let hour = |at: u32| at / 3600 % 24;
    let day = |at: u32| (u64::from(at) / 86_400 + 4) % 7;
    let working = busy_in(&history[0].1, |at| {
        (1..=5).contains(&day(at)) && (10..18).contains(&hour(at))
    });
    let other = busy_in(&history[0].1, |at| {
        !((1..=5).contains(&day(at)) && (10..18).contains(&hour(at)))
    });
    assert!(working > 5.0 * other, "{working} vs {other}");
    let backup = busy_in(&history[1].1, |at| hour(at) == 2);
    let rest = busy_in(&history[1].1, |at| hour(at) != 2);
    assert!(backup > 20.0 * rest.max(1.0), "{backup} vs {rest}");
}

#[test]
fn temperatures_stay_between_36_and_52_and_hours_align() {
    for (_, tiered) in fake_history() {
        for point in tiered.hour.iter().filter(|p| p.secs > 0) {
            assert!((36..=52).contains(&point.temp_c), "{}", point.temp_c);
            assert_eq!(point.at % 3600, 0);
        }
        assert!(tiered.minute.iter().all(|p| p.at % 60 == 0 && p.secs == 60));
        let last = tiered.hour.iter().last().unwrap();
        assert!(last.at <= u32::try_from(crate::fake_data::NOW_MS / 1000).unwrap());
    }
}

#[test]
fn fake_points_round_trip_through_the_record_format() {
    let point = fake_history()[0].1.minute.iter().nth(700).copied().unwrap();
    let mut bytes = [0; DiskPoint::SIZE];
    point.write(&mut bytes);
    assert_eq!(DiskPoint::read(&bytes), point);
}

#[test]
fn live_counters_advance_by_a_second_and_yield_sane_rates_and_a_reset_gap() {
    let mut source = FakeCounters::new();
    let devices = source.devices();
    assert_eq!(
        devices.iter().map(|d| d.local.as_str()).collect::<Vec<_>>(),
        ["disk0", "disk1"]
    );
    let first = source.read();
    let second = source.read();
    for ((_, a), (_, b)) in first.iter().zip(&second) {
        let rates = rates(a.as_ref().unwrap(), b.as_ref().unwrap()).unwrap();
        assert!((rates.secs - 1.0).abs() < 1e-3);
        assert!(rates.read_bps > 0.0 && (0.0..=100.0).contains(&rates.busy_pct.unwrap()));
        assert!(rates.read_ms.unwrap() > 0.0 && rates.queue.unwrap() >= 0.0);
    }
    source.reset();
    let third = source.read();
    assert!(
        rates(second[0].1.as_ref().unwrap(), third[0].1.as_ref().unwrap()).is_none(),
        "a reset drops the interval"
    );
    assert!(rates(second[1].1.as_ref().unwrap(), third[1].1.as_ref().unwrap()).is_some());
}
