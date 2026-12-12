//! Which volumes the Space pane offers, the scan marks and the forecast line.

use super::*;
use crate::app::for_tests;

#[test]
fn short_names_drop_the_trailing_slash() {
    assert_eq!(short("C:\\"), "C:");
    assert_eq!(short("/"), "/");
    assert_eq!(short("/mnt/data/"), "/mnt/data");
}

#[test]
fn a_disk_offers_its_own_volumes_and_all_offers_everything() {
    let app = for_tests();
    let act = &app.disks.activity;
    let all = mounts(&app, None);
    assert_eq!(all.len(), 3);
    let disk0 = mounts(&app, Some(&act.series[0]));
    assert_eq!(disk0, ["C:\\"], "Disk 0 holds C:");
    let disk1 = mounts(&app, Some(&act.series[1]));
    assert_eq!(disk1, ["D:\\", "E:\\"]);
}

#[test]
fn a_disk_the_snapshot_does_not_know_falls_back_to_every_volume() {
    let mut app = for_tests();
    app.disks.activity.series[0].key = "unknown".into();
    app.disks.activity.series[0].info.number = Some(9);
    let rings = app.disks.activity.series[0].clone();
    assert_eq!(mounts(&app, Some(&rings)).len(), 3);
}

#[test]
fn the_fake_scan_of_c_is_marked_with_its_size() {
    let app = for_tests();
    let now = f64::from(app.disks.activity.clock());
    let marks = scan_marks(&app, "c:", now - 90.0 * 86_400.0);
    assert_eq!(marks.len(), 1);
    assert!((now - marks[0].0 - 9.0 * 86_400.0).abs() < 1.0);
    assert!(
        marks[0].1.contains("GB") || marks[0].1.contains("GiB"),
        "{}",
        marks[0].1
    );
    assert!(scan_marks(&app, "D:\\", 0.0).is_empty());
    assert!(
        scan_marks(&app, "C:\\", now).is_empty(),
        "older than the window"
    );
}

#[test]
fn the_forecast_line_runs_from_the_last_point_at_the_fitted_pace_and_stops_30_days_ahead() {
    let now = 1_000_000.0;
    let fc = Forecast {
        per_day: 1000.0,
        full_at: now + 400.0 * 86_400.0,
        r2: 1.0,
    };
    let line = extension((now, 5_000), &fc, now);
    assert_eq!(line.len(), 2);
    assert_eq!(line[0], (now, Some(5_000.0)));
    assert_eq!(line[1].0, now + 30.0 * 86_400.0);
    assert!((line[1].1.unwrap() - 35_000.0).abs() < 1.0);
    let soon = Forecast {
        full_at: now + 5.0 * 86_400.0,
        ..fc
    };
    assert_eq!(
        extension((now, 5_000), &soon, now)[1].0,
        now + 5.0 * 86_400.0
    );
}
