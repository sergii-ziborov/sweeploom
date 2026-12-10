use super::*;
use crate::{Pressure, WifiBand};

const ALL: Want = Want {
    gpu: true,
    mem_detail: true,
    cpu_detail: true,
};

fn readings(seed: u64, count: usize) -> Vec<Reading> {
    let mut source = FakeSource::new(seed);
    (0..count).map(|_| source.read(ALL)).collect()
}

#[test]
fn the_same_seed_replays_the_same_history_and_other_seeds_differ() {
    assert_eq!(readings(7, 30), readings(7, 30));
    assert_ne!(readings(7, 30), readings(8, 30));
}

#[test]
fn counters_only_grow_and_time_advances_by_seconds() {
    let all = readings(1, 40);
    for pair in all.windows(2) {
        assert_eq!(pair[1].at_ms - pair[0].at_ms, 1000);
        for (a, b) in pair[0].net.iter().zip(&pair[1].net) {
            assert!(b.rx > a.rx && b.tx > a.tx, "{}", a.name);
        }
        assert_eq!(
            pair[1].cpu.uptime_s.unwrap() - pair[0].cpu.uptime_s.unwrap(),
            1
        );
    }
    assert_eq!(all[0].at_ms, START_MS);
}

#[test]
fn the_cpu_split_adds_up_and_the_clock_stays_between_base_and_max() {
    for reading in readings(3, 60) {
        let cpu = reading.cpu;
        let parts = cpu.user_pct.unwrap()
            + cpu.kernel_pct.unwrap()
            + cpu.interrupt_pct.unwrap()
            + cpu.dpc_pct.unwrap();
        assert!((parts - cpu.total_pct.unwrap()).abs() < 0.01);
        let clock = cpu.clock_mhz.unwrap();
        assert!(
            (cpu.base_mhz.unwrap()..=cpu.max_mhz.unwrap()).contains(&clock),
            "{clock}"
        );
        assert_eq!(cpu.cores.len(), 16);
        assert!(cpu.parked() <= 4);
        assert!(cpu.power_plan.is_some() && cpu.handles.is_some() && cpu.queue_len.is_some());
    }
    let mut source = FakeSource::new(1);
    assert!(
        source.read(Want::default()).cpu.cores.is_empty(),
        "per-core detail only when asked"
    );
}

#[test]
fn memory_composition_adds_up_to_the_total_and_the_pressure_is_normal() {
    let mem = readings(5, 1).remove(0).mem;
    let parts =
        mem.in_use.unwrap() + mem.modified.unwrap() + mem.standby.unwrap() + mem.free.unwrap();
    assert_eq!(parts, mem.total);
    assert_eq!(mem.available, mem.standby.unwrap() + mem.free.unwrap());
    let standby =
        mem.standby_normal.unwrap() + mem.standby_core.unwrap() + mem.standby_reserve.unwrap();
    assert_eq!(standby, mem.standby.unwrap());
    assert!(mem.zeroed.unwrap() <= mem.free.unwrap());
    assert_eq!(mem.hardware_reserved.unwrap() + mem.total, 32 << 30);
    assert!(mem.commit_used.unwrap() < mem.commit_limit.unwrap());
    assert!(mem.commit_peak.unwrap() >= mem.commit_used.unwrap());
    assert_eq!(mem.page_files.len(), 1);
    assert!(mem.paged_pool.is_some() && mem.nonpaged_pool.is_some() && mem.compressed.is_some());
    assert_eq!(mem.pressure, Pressure::Normal);
    assert!(!mem.pressure_why.is_empty());
}

#[test]
fn the_gpu_has_two_adapters_and_appears_from_the_second_reading_when_asked() {
    let all = readings(2, 3);
    assert!(all[0].gpu.is_none(), "rates need two collections");
    let gpu = all[1].gpu.as_ref().unwrap();
    assert_eq!(gpu.adapters.len(), 2);
    assert!(
        gpu.adapters
            .iter()
            .all(|a| a.name.is_some() && a.dedicated_total.is_some())
    );
    assert!(gpu.engines.iter().any(|e| e.kind == "3D"));
    assert_eq!(gpu.per_pid[0].pid, 3388);
    assert!(
        gpu.per_pid
            .windows(2)
            .all(|w| w[0].total_pct >= w[1].total_pct),
        "busiest first"
    );
    let mut source = FakeSource::new(2);
    source.read(Want::default());
    assert!(source.read(Want::default()).gpu.is_none(), "not asked for");
    assert!(source.gpu_present());
}

#[test]
fn the_network_has_wifi_and_ethernet_with_details() {
    let mut source = FakeSource::new(9);
    let totals = source.read(ALL).net;
    let adapters = source.net_detail();
    assert_eq!(totals.len(), 2);
    assert_eq!(
        adapters.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
        totals.iter().map(|t| t.id.clone()).collect::<Vec<_>>()
    );
    let wifi = adapters[0].wifi.as_ref().unwrap();
    assert_eq!((wifi.band, wifi.channel), (Some(WifiBand::Ghz5), Some(36)));
    assert!(wifi.ssid.is_some() && wifi.signal_pct.is_some() && wifi.rssi_dbm.unwrap() < 0);
    assert!(
        adapters[1].wifi.is_none()
            && !adapters[1].gateways.is_empty()
            && !adapters[1].dns.is_empty()
    );
    assert!(
        adapters
            .iter()
            .all(|a| a.up && !a.ipv4.is_empty() && a.mac.is_some() && a.mtu.is_some())
    );
}

#[test]
fn static_info_and_process_memory_are_filled_in() {
    let mut source = FakeSource::new(4);
    let info = source.static_info();
    assert_eq!(
        (info.cpu.performance_cores, info.cpu.efficiency_cores),
        (Some(4), Some(12))
    );
    assert_eq!(info.cpu.logical_cores, 16);
    assert_eq!(info.cpu.cache_total_kib(3), 24_576);
    assert!(info.cpu.cache_total_kib(1) > 0 && info.cpu.cache_total_kib(2) > 0);
    assert_eq!(
        (
            info.ram.slots_used,
            info.ram.speed_mts(),
            info.ram.configured_mts()
        ),
        (Some(2), Some(5600), Some(5600))
    );
    assert_eq!(
        info.ram.modules.iter().map(|m| m.size).sum::<u64>(),
        32 << 30
    );
    assert!(info.os.unwrap().contains("Windows"));
    let first = source.process_memory(&[100, 200]);
    assert_eq!(first.len(), 2);
    assert!(
        first.iter().all(|p| p.growth_bps.is_none()),
        "no growth before a second reading"
    );
    source.read(ALL);
    let second = source.process_memory(&[100]);
    assert_eq!(second[0].growth_bps, Some(4096.0));
    assert!(second[0].working_set > second[0].private_bytes.unwrap());
}
