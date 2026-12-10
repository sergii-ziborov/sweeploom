//! Contract tests of the Wi-Fi stub (W2-0).

use super::*;

#[test]
fn the_stub_starts_nothing_judges_nothing_and_keeps_the_switch() {
    let mut wifi = WifiWatch::new(Source::None);
    assert!(wifi.status().is_none() && !wifi.is_enabled());
    wifi.set_enabled(true, None, Options::default());
    assert!(wifi.is_enabled());
    wifi.set_visible(true);
    assert!(
        wifi.poll(SystemTime::UNIX_EPOCH, &HashSet::new())
            .is_empty()
    );
    wifi.set_enabled(false, None, Options::default());
    assert!(!wifi.is_enabled());
}

#[test]
fn a_fake_source_can_be_built_in_tests() {
    let base = SystemTime::UNIX_EPOCH;
    let events = sweeploom_watchos::wifi::fake::win_drops(base);
    let mut wifi = WifiWatch::new(Source::Fake(events));
    assert!(
        wifi.poll(base, &HashSet::new()).is_empty(),
        "the judge lands with W2"
    );
}
