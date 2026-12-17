use super::*;
use crate::DriverInfo;

const GIB: u64 = 1 << 30;

fn kind(bits: Option<u32>, ded: Option<u64>, shared: Option<u64>, eng: &[&str]) -> AdapterKind {
    classify(bits, ded, shared, eng, false)
}

#[test]
fn the_type_bits_tell_the_kinds_apart() {
    assert_eq!(kind(Some(0x232B), None, None, &[]), AdapterKind::Integrated);
    assert_eq!(
        classify(Some(0x2901), None, None, &[], true),
        AdapterKind::Npu
    );
    assert_eq!(
        kind(Some(0x2901), None, None, &["Neural"]),
        AdapterKind::Npu
    );
    assert_eq!(
        kind(Some(0x2901), None, None, &["Compute"]),
        AdapterKind::Discrete
    );
    assert_eq!(kind(Some(0x105), None, None, &[]), AdapterKind::Software);
    assert_eq!(kind(Some(0x0011), None, None, &[]), AdapterKind::Discrete);
}

#[test]
fn without_decisive_bits_the_sizes_and_engines_decide() {
    assert_eq!(
        kind(Some(0x0003), Some(8 * GIB), None, &[]),
        AdapterKind::Discrete
    );
    let small = Some(128 << 20);
    let all = Some(33_812_275_200);
    assert_eq!(kind(None, small, all, &["3D"]), AdapterKind::Integrated);
    assert_eq!(kind(None, None, None, &["Neural"]), AdapterKind::Npu);
    assert_eq!(
        kind(None, None, None, &["Neural", "3D"]),
        AdapterKind::Unknown
    );
    assert_eq!(kind(None, None, None, &[]), AdapterKind::Unknown);
}

fn owner_igpu() -> GpuAdapter {
    GpuAdapter {
        luid: "0x00000000_0x0000C3F2".to_owned(),
        name: Some("Intel(R) Graphics".to_owned()),
        kind: AdapterKind::Integrated,
        dedicated_used: Some(60 << 20),
        dedicated_total: Some(134_217_728),
        shared_used: Some(2_405_892_096),
        shared_total: Some(33_812_275_200),
        ..GpuAdapter::default()
    }
}

#[test]
fn an_integrated_gpu_counts_its_shared_memory() {
    let mem = owner_igpu().memory();
    assert_eq!(mem.pool, MemPool::Shared);
    assert_eq!(
        (mem.used, mem.total),
        (Some(2_405_892_096), Some(33_812_275_200))
    );
    assert_eq!(mem.reserved, Some(134_217_728));
    let card = GpuAdapter {
        kind: AdapterKind::Discrete,
        dedicated_used: Some(GIB),
        dedicated_total: Some(8 * GIB),
        ..GpuAdapter::default()
    };
    let mem = card.memory();
    assert_eq!(
        (mem.pool, mem.used, mem.total, mem.reserved),
        (MemPool::Dedicated, Some(GIB), Some(8 * GIB), None)
    );
    let no_card_memory = GpuAdapter {
        kind: AdapterKind::Unknown,
        shared_total: Some(GIB),
        ..GpuAdapter::default()
    };
    assert_eq!(no_card_memory.memory().pool, MemPool::Shared);
}

#[test]
fn short_names_drop_the_marks_and_the_vendor() {
    let named = |n: &str| GpuAdapter {
        name: Some(n.to_owned()),
        ..GpuAdapter::default()
    };
    assert_eq!(named("Intel(R) Graphics").short_name(), "Intel Graphics");
    assert_eq!(
        named("Intel(R) Arc(TM) Graphics").short_name(),
        "Intel Arc Graphics"
    );
    assert_eq!(named("Intel(R) AI Boost").short_name(), "Intel AI Boost");
    assert_eq!(
        named("NVIDIA GeForce RTX 4060 Laptop GPU").short_name(),
        "RTX 4060"
    );
    assert_eq!(named("AMD Radeon(TM) RX 7600").short_name(), "RX 7600");
    assert_eq!(
        named("AMD Radeon(TM) Graphics").short_name(),
        "AMD Radeon Graphics"
    );
    let none = GpuAdapter {
        luid: "0x00000000_0x0000C3F2".to_owned(),
        ..GpuAdapter::default()
    };
    assert_eq!(none.short_name(), "GPU \u{2026}C3F2");
    assert_eq!(GpuAdapter::default().short_name(), "GPU \u{2026}");
}

#[test]
fn dates_and_event_times_parse() {
    assert_eq!(parse_driver_date("8-20-2026"), Some((2026, 8, 20)));
    assert_eq!(parse_driver_date("2026-08-20"), Some((2026, 8, 20)));
    assert_eq!(parse_driver_date("13-40-2026"), None);
    assert_eq!(parse_driver_date("soon"), None);
    let xml =
        "<Event><System><TimeCreated SystemTime='2026-12-01T10:22:33.1234567Z'/></System></Event>";
    assert_eq!(parse_event_time(xml), Some(1_796_120_553));
    let quoted = xml.replace('\'', "\"");
    assert_eq!(parse_event_time(&quoted), Some(1_796_120_553));
    assert_eq!(parse_event_time("<Event/>"), None);
    assert_eq!(parse_event_time("SystemTime='bad'"), None);
    assert_eq!(parse_event_time("SystemTime="), None);
    assert_eq!(date_unix((1970, 1, 2)), 86_400);
}

#[test]
fn problem_codes_have_words() {
    assert_eq!(problem_text(43), "Stopped by Windows");
    assert_eq!(problem_text(22), "Disabled");
    assert_eq!(problem_text(12), "code 12");
}

#[test]
fn issues_follow_the_thresholds() {
    let now = date_unix((2026, 12, 10));
    let mut a = owner_igpu();
    assert!(device_issues(&a, None, now).is_empty());
    assert_eq!(device_issues(&a, Some(0), now), Vec::new());
    assert_eq!(
        device_issues(&a, Some(43), now),
        vec![GpuIssue::Problem { code: 43 }]
    );
    // 89 % of the pool is fine, 90 % is not.
    let total = 33_812_275_200_u64;
    a.shared_used = Some(total / 100 * 89);
    assert!(device_issues(&a, None, now).is_empty());
    a.shared_used = Some(total / 10 * 9);
    assert_eq!(
        device_issues(&a, None, now),
        vec![GpuIssue::MemoryNearlyFull {
            used: total / 10 * 9,
            total
        }]
    );
    // A driver 730 days old is fine, 731 is old.
    a.shared_used = Some(0);
    a.driver = DriverInfo {
        date: Some((2024, 12, 10)),
        ..DriverInfo::default()
    };
    let age = (now - date_unix((2024, 12, 10))) / 86_400;
    assert_eq!(age, 730);
    assert!(device_issues(&a, None, now).is_empty());
    assert_eq!(
        device_issues(&a, None, now + 86_400),
        vec![GpuIssue::OldDriver { age_days: 731 }]
    );
}

#[test]
fn an_unnamed_npu_is_not_called_a_gpu() {
    let npu = GpuAdapter {
        luid: "0x00000000_0x000113E6".to_owned(),
        kind: AdapterKind::Npu,
        ..GpuAdapter::default()
    };
    assert_eq!(npu.short_name(), "NPU \u{2026}13E6");
}
