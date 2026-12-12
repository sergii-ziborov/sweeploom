//! Volume points: the window, the names, the fake set's forecasts and the files.

use std::fs;

use super::super::forecast::forecast;
use super::super::tests::scratch;
use super::*;

const NOW: u32 = 1_796_904_000;

#[test]
fn drive_names_match_across_case_and_trailing_slashes() {
    assert!(same_mount("C:\\", "c:"));
    assert!(same_mount("/mnt/data/", "/mnt/data"));
    assert!(!same_mount("C:\\", "D:\\"));
}

#[test]
fn the_window_is_the_last_days_oldest_first() {
    let series = fake(NOW);
    let all = points(&series, Path::new("C:\\"), 90, NOW);
    assert_eq!(all.len(), 2160);
    let month = points(&series, Path::new("c:"), 30, NOW);
    assert!((720..=722).contains(&month.len()), "{}", month.len());
    assert!(month.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(points(&series, Path::new("Z:\\"), 30, NOW).is_empty());
    assert!(points(&series, Path::new("C:\\"), 30, NOW - 100 * 86_400).is_empty());
}

#[test]
fn the_fake_c_drive_has_a_forecast_and_the_quiet_ones_do_not() {
    let series = fake(NOW);
    let now = f64::from(NOW);
    let c = forecast(&points(&series, Path::new("C:\\"), 90, NOW), now).expect("C: climbs");
    assert!(((c.per_day / f64::from(1_u32 << 30)) - 0.9).abs() < 0.05);
    let days = (c.full_at - now) / 86_400.0;
    assert!((250.0..450.0).contains(&days), "{days}");
    assert!(forecast(&points(&series, Path::new("D:\\"), 90, NOW), now).is_none());
}

#[test]
fn points_are_kept_across_a_restart() {
    let dir = scratch("volumes-restart");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let mut series = Vec::new();
    let volume = vec![(PathBuf::from("C:\\"), 1_000_000_u64, 400_000_u64)];
    record(&mut series, Some(&store), &volume, 1_000_000_000);
    assert!(series[0].dirty);
    save(&mut series, &store);
    assert!(!series[0].dirty);
    let mut again = Vec::new();
    record(&mut again, Some(&store), &volume, 1_000_000_000 + 10_000);
    assert_eq!(
        again[0].ring.len(),
        1,
        "loaded, and nothing new within the hour"
    );
    assert_eq!(again[0].ring.iter().next().map(|p| p.used), Some(600_000));
    store.release();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_clock_that_went_back_records_again() {
    let mut series = Vec::new();
    let volume = vec![(PathBuf::from("C:\\"), 1_000_000_u64, 400_000_u64)];
    record(&mut series, None, &volume, 2_000_000_000);
    record(&mut series, None, &volume, 1_000_000_000);
    assert_eq!(series[0].ring.len(), 2);
}
