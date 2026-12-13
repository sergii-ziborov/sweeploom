//! Windows backend tests of health, optimize history, the registry and host facts.
//! Pure, run on every OS, never open a disk.

use crate::model::DiskId;
use crate::model_more::{HealthStatus, NvmeHealth};
use crate::model_volume::VolumeId;
use crate::win::health::{self, Temperature};
use crate::win::{host, registry};

const TEMPERATURE: &[u8] = include_bytes!("fixtures/temperature.bin");
const NVME: &[u8] = include_bytes!("fixtures/nvme_health.bin");

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    bytes[at..at + data.len()].copy_from_slice(data);
}

fn nvme() -> NvmeHealth {
    health::nvme_log_from_reply(NVME).unwrap()
}

#[test]
fn the_nvme_fixture_decodes_the_health_log() {
    let log = nvme();
    assert_eq!(log.critical_warning, 0);
    assert_eq!(log.spare_pct, 100);
    assert_eq!(log.spare_threshold_pct, 10);
    assert_eq!(log.used_pct, 3);
    assert_eq!(log.unsafe_shutdowns, 23);
    assert_eq!(log.media_errors, 0);
    assert!((1000..2000).contains(&log.power_on_hours));
    assert!(log.data_written_units > log.data_read_units / 100);
    assert!((300..400).contains(&log.temperature_k));
    assert_eq!(health::nvme_query().len(), 48);
    assert!(health::nvme_log_from_reply(&NVME[..100]).is_err());
}

#[test]
fn the_temperature_fixture_has_thresholds_and_a_reading() {
    let temperature = health::parse_temperature(TEMPERATURE).unwrap();
    assert_eq!(temperature.critical, Some(88));
    assert!(temperature.warning.is_some_and(|w| w > 60));
    assert!(temperature.current.is_some_and(|c| (10..90).contains(&c)));
}

#[test]
fn a_three_sensor_descriptor_reads_the_first_entry() {
    let mut bytes = vec![0_u8; 72];
    put(&mut bytes, 8, &88_i16.to_le_bytes());
    put(&mut bytes, 10, &83_i16.to_le_bytes());
    put(&mut bytes, 12, &3_u16.to_le_bytes());
    for (index, degrees) in [41_i16, 43, 40].iter().enumerate() {
        put(&mut bytes, 24 + index * 16 + 2, &degrees.to_le_bytes());
    }
    let temperature = health::parse_temperature(&bytes).unwrap();
    assert_eq!(
        temperature,
        Temperature {
            current: Some(41),
            warning: Some(83),
            critical: Some(88)
        }
    );
    put(&mut bytes, 12, &0_u16.to_le_bytes());
    assert_eq!(health::parse_temperature(&bytes).unwrap().current, None);
}

fn log(configure: impl Fn(&mut NvmeHealth)) -> NvmeHealth {
    let mut log = nvme();
    configure(&mut log);
    log
}

#[test]
fn status_follows_the_rules_of_section_3_6() {
    let id = DiskId {
        number: 0,
        unique: "u".to_owned(),
    };
    let healthy = health::compose(&id, None, Some(nvme()), Vec::new(), Some(true));
    assert_eq!(healthy.status, HealthStatus::Healthy);
    assert!(
        healthy.temperature_c.is_some(),
        "falls back to the log's kelvin"
    );
    let check = |configure: fn(&mut NvmeHealth), want: HealthStatus| {
        let found = health::assess(Some(&log(configure)), Some(40), Some(83), None).0;
        assert_eq!(found, want);
    };
    check(|l| l.critical_warning = 1, HealthStatus::Failing);
    check(|l| l.spare_pct = 5, HealthStatus::Failing);
    check(|l| l.used_pct = 90, HealthStatus::Warning);
    check(|l| l.media_errors = 2, HealthStatus::Warning);
    check(|l| l.used_pct = 89, HealthStatus::Healthy);
    let hot = health::assess(Some(&nvme()), Some(84), Some(83), None);
    assert_eq!(hot.0, HealthStatus::Warning);
    assert!(hot.1[0].contains("84"));
    assert_eq!(
        health::assess(None, None, None, None).0,
        HealthStatus::Unknown
    );
}

#[test]
fn systemtime_decodes_to_unix_milliseconds() {
    let mut bytes = [0_u8; 16];
    put(&mut bytes, 0, &2026_u16.to_le_bytes());
    put(&mut bytes, 2, &12_u16.to_le_bytes());
    put(&mut bytes, 6, &10_u16.to_le_bytes());
    put(&mut bytes, 8, &12_u16.to_le_bytes());
    assert_eq!(registry::systemtime_ms(&bytes), Some(1_796_904_000_000));
    put(&mut bytes, 12, &15_u16.to_le_bytes());
    put(&mut bytes, 14, &250_u16.to_le_bytes());
    assert_eq!(registry::systemtime_ms(&bytes), Some(1_796_904_015_250));
    assert_eq!(registry::systemtime_ms(&[0; 16]), None);
    assert_eq!(registry::systemtime_ms(&[0; 4]), None);
}

#[test]
fn optimize_stats_say_never_when_the_time_is_zero() {
    let id = VolumeId(r"\\?\Volume{7a5dfad9-1352-4a38-b65c-9eab67982b06}\".to_owned());
    assert_eq!(
        registry::stats_key(&id).as_deref(),
        Some("Volume{7a5dfad9-1352-4a38-b65c-9eab67982b06}")
    );
    let mut when = [0_u8; 16];
    put(&mut when, 0, &2026_u16.to_le_bytes());
    put(&mut when, 2, &12_u16.to_le_bytes());
    put(&mut when, 6, &10_u16.to_le_bytes());
    let stats = registry::build_stats(
        Some(&when),
        Some(&[0; 16]),
        Some(38),
        Some(900),
        Some(5),
        &|ms| ms,
    );
    assert_eq!(stats.fragmentation_pct, Some(38));
    assert_eq!(stats.fragmented_files, Some(900));
    assert_eq!(stats.last_full_ms, None);
    let never = registry::build_stats(Some(&[0; 16]), None, Some(0), Some(0), Some(0), &|ms| ms);
    assert_eq!(never.last_run_ms, None);
    assert_eq!(never.fragmentation_pct, None);
    assert_eq!(registry::trim_from(Some(0), None), Some(true));
    assert_eq!(registry::trim_from(None, Some(1)), Some(false));
    assert_eq!(registry::trim_from(None, None), None);
}

#[test]
fn registry_values_decode_by_type() {
    let dword = registry::Value {
        kind: 4,
        data: 7_u32.to_le_bytes().to_vec(),
    };
    assert_eq!(dword.number(), Some(7));
    let units: Vec<u16> = "?:\\pagefile.sys\0D:\\p.sys 1 2\0\0"
        .encode_utf16()
        .collect();
    let multi = registry::Value {
        kind: 7,
        data: units.iter().flat_map(|u| u.to_le_bytes()).collect(),
    };
    assert_eq!(multi.lines(), ["?:\\pagefile.sys", "D:\\p.sys 1 2"]);
    assert_eq!(multi.number(), None);
}

#[test]
fn paging_files_and_battery_decode() {
    use host::PagingEntry::{Any, Drive};
    let lines: Vec<String> = [
        "?:\\pagefile.sys",
        "d:\\pagefile.sys 0 0",
        "\\??\\E:\\pf.sys",
        "junk",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    assert_eq!(
        host::parse_paging_files(&lines),
        [Any, Drive('D'), Drive('E')]
    );
    assert_eq!(host::battery_of(1, 128, 255), None);
    assert_eq!(
        host::battery_of(1, 8, 80).map(|b| (b.on_battery, b.percent)),
        Some((false, 80))
    );
    assert_eq!(
        host::battery_of(0, 1, 255).map(|b| (b.on_battery, b.percent)),
        Some((true, 0))
    );
}

#[test]
fn the_helper_protects_the_folders_of_the_account_that_asked() {
    let mut facts = crate::fake_data::host();
    let admin = facts.profile_volume.clone().unwrap();
    let user = VolumeId(r"\\?\Volume{d}\".to_owned());
    host::apply_client(&mut facts, user.clone(), Some(user.clone()));
    assert_eq!(facts.profile_volume, Some(user.clone()));
    assert!(facts.app_volumes.contains(&admin) && facts.app_volumes.contains(&user));
    let value = registry::Value {
        kind: 2,
        data: "D:\\Users\\a\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect(),
    };
    assert_eq!(value.text().as_deref(), Some(r"D:\Users\a"));
    let block = crate::win::guard::unread_sector();
    assert_eq!(block.rule, crate::model_ops::Rule::BitLockerOn);
    assert_eq!(
        crate::win::guard::partition_path(2, 3),
        r"\\?\GLOBALROOT\Device\Harddisk2\Partition3"
    );
}
