//! Pure parts of the modal bodies (11.3): the disk forecast, the leak-suspect growth, the network
//! rates and the fact tables built from the fake host.

use sweeploom_hostperf::fake::FakeSource;
use sweeploom_hostperf::{HostSource, IfKind, IfTotals, RamInfo, Want};

use crate::theme::Tone;

fn totals(id: &str, rx: u64, tx: u64) -> IfTotals {
    IfTotals {
        id: id.to_owned(),
        name: id.to_owned(),
        kind: IfKind::Ethernet,
        speed_bps: None,
        rx,
        tx,
    }
}

#[test]
fn the_disk_forecast_needs_a_day_and_growth() {
    const GB: u64 = 1_000_000_000;
    let day = 86_400.0;
    let growing = [(0.0, 100 * GB, 500 * GB), (2.0 * day, 120 * GB, 500 * GB)];
    let days = super::disk::forecast_days(&growing).expect("two days of growth");
    assert!(
        (days - 38.0).abs() < 0.5,
        "380 GB left at 10 GB a day: {days}"
    );
    assert_eq!(
        super::disk::forecast_text(&growing),
        "full in about 38 days"
    );
    let short = [(0.0, 100 * GB, 500 * GB), (3600.0, 120 * GB, 500 * GB)];
    assert_eq!(super::disk::forecast_days(&short), None);
    assert_eq!(super::disk::forecast_text(&short), "steady");
    let shrinking = [(0.0, 120 * GB, 500 * GB), (2.0 * day, 100 * GB, 500 * GB)];
    assert_eq!(super::disk::forecast_days(&shrinking), None);
    assert_eq!(super::disk::forecast_text(&[]), "history builds hourly");
    let slow = [
        (0.0, 100 * GB, 500 * GB),
        (2.0 * day, 100 * GB + 1, 500 * GB),
    ];
    assert_eq!(super::disk::forecast_text(&slow), "growing slowly");
}

#[test]
fn growth_marks_leak_suspects_and_stays_quiet_on_noise() {
    let (text, tone) = super::memory_apps::growth(Some(super::memory_apps::LEAK_BPS));
    assert!(text.starts_with('+'), "{text}");
    assert_eq!(tone, Tone::Warn);
    assert_eq!(super::memory_apps::growth(Some(10_000.0)).1, Tone::Caution);
    assert_eq!(super::memory_apps::growth(Some(-10_000.0)).1, Tone::Ok);
    assert_eq!(super::memory_apps::growth(Some(100.0)).0, "steady");
    assert_eq!(super::memory_apps::growth(None).1, Tone::Neutral);
}

#[test]
fn rates_ignore_new_and_reset_interfaces() {
    let before = [totals("a", 1000, 500), totals("b", 9000, 9000)];
    let now = [
        totals("a", 3000, 1500),
        totals("b", 10, 10),
        totals("c", 50, 50),
    ];
    let rates = super::sampler::rates(&before, &now, 2.0);
    assert_eq!(rates["a"], (1000.0, 500.0));
    assert_eq!(
        rates["b"],
        (0.0, 0.0),
        "a counter that went down counts as zero"
    );
    assert_eq!(rates["c"], (0.0, 0.0), "a new interface counts as zero");
}

#[test]
fn every_fact_of_the_fake_host_has_a_plain_hover() {
    let mut source = FakeSource::new(7);
    let want = Want {
        gpu: true,
        mem_detail: true,
        cpu_detail: true,
    };
    let reading = source.read(want);
    let info = source.static_info();
    let mut facts = super::memory_parts::rows(&reading.mem, Some(1 << 30));
    facts.extend(super::cpu_details::rows(&reading.cpu, &info.cpu));
    facts.extend(super::memory_hw::rows(&info.ram, reading.mem.total));
    for adapter in source.net_detail() {
        super::network_adapters::adapter_facts(&mut facts, &adapter, (1.0, 2.0));
    }
    assert!(facts.len() > 40, "detailed: {} facts", facts.len());
    for fact in facts.iter().filter(|fact| !fact.value.is_empty()) {
        assert!(!fact.help.is_empty(), "{} has a hover", fact.label);
        assert!(fact.help.len() < 220, "{}: one plain line", fact.label);
    }
}

#[test]
fn hardware_without_a_firmware_table_says_so_instead_of_inventing_slots() {
    let facts = super::memory_hw::rows(&RamInfo::default(), 16 << 30);
    assert!(facts.iter().all(|fact| !fact.value.contains("of 0")));
}
