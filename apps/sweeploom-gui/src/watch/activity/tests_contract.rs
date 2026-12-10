//! Contract tests of the activity stub (W2-0).

use super::*;

#[test]
fn the_seven_metrics_have_unique_ids_and_the_floors_of_the_spec() {
    let ids: HashSet<_> = Metric::ALL.iter().map(|m| m.id()).collect();
    assert_eq!(ids.len(), 7);
    let json = serde_json::to_string(&Metric::Conns).unwrap();
    assert_eq!(json, "\"conns\"");
    let floors = Floors::default();
    assert_eq!(
        [
            floors.cpu,
            floors.read,
            floors.write,
            floors.up,
            floors.down,
            floors.conns,
            floors.kids
        ],
        [50.0, 20.0, 20.0, 1.0, 10.0, 30.0, 10.0]
    );
}

#[test]
fn the_default_settings_are_those_of_the_spec_and_round_trip() {
    let settings = Settings::default();
    assert_eq!(settings.sensitivity, Sensitivity::Normal);
    assert_eq!(settings.sensitivity.thresholds(), (4.0, 5.0));
    assert_eq!(Sensitivity::Low.thresholds(), (5.0, 8.0));
    assert_eq!(Sensitivity::High.thresholds(), (3.0, 3.0));
    assert!(settings.trend && settings.wifi_pmf_note && settings.mac_log && !settings.wifi_monitor);
    assert_eq!(
        (
            settings.horizon_min,
            settings.usb_bulk_mbps,
            settings.wifi_drops
        ),
        (2, 5.0, (3, 10))
    );
    let text = serde_json::to_string(&settings).unwrap();
    assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    assert!(text.contains("\"sensitivity\":\"normal\""));
    let options = settings.wifi_options();
    assert!(options.mac_log && !options.monitor);
}

#[test]
fn the_stub_judges_nothing_stores_nothing_and_clears_without_touching_settings() {
    let mut activity = Activity::new(None);
    assert!(activity.nudges().is_empty() && activity.status_line().is_none());
    assert!(activity.series("c:\\x.exe", Metric::Write).is_none());
    let mut places = Places::default();
    assert!(!activity.tick(SystemTime::UNIX_EPOCH, &mut places));
    activity.on_files(&[], SystemTime::UNIX_EPOCH);
    activity.flush();
    activity.settings_mut().horizon_min = 4;
    activity.clear();
    assert_eq!(
        activity.settings().horizon_min,
        4,
        "Clear keeps the settings"
    );
    assert_eq!(extra(&[], &places), Touched::default());
    assert!(Activity::new(Some(Path::new("."))).app_data.is_some());
}
