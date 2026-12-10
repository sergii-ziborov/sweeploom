use super::*;
use crate::gpu_instance;

#[test]
fn the_time_split_adds_up_and_kernel_excludes_idle_interrupts_and_dpcs() {
    let before = Times::default();
    // 1000 ticks: 600 idle (counted in kernel), 300 kernel busy (of which 20 irq, 30 dpc), 100 user.
    let after = Times {
        idle: 600,
        kernel: 900,
        user: 100,
        dpc: 30,
        interrupt: 20,
        interrupts: 5,
    };
    let s = split(before, after).unwrap();
    assert!((s.total - 40.0).abs() < 0.01);
    assert!((s.user - 10.0).abs() < 0.01);
    assert!((s.kernel - 25.0).abs() < 0.01);
    assert!((s.interrupt - 2.0).abs() < 0.01 && (s.dpc - 3.0).abs() < 0.01);
    assert!((s.user + s.kernel + s.interrupt + s.dpc - s.total).abs() < 0.01);
    assert_eq!(split(after, after), None, "no time passed");
    assert_eq!(split(after, before), None, "a counter went back");
}

#[test]
fn the_clock_verdict_names_throttling_and_limits() {
    assert_eq!(
        throttle(Some(1200), Some(2400), Some(100.0), 90.0),
        Throttle::Throttled
    );
    assert_eq!(
        throttle(Some(1200), Some(2400), Some(100.0), 5.0),
        Throttle::None,
        "idle clocks down"
    );
    assert_eq!(
        throttle(Some(3000), Some(2400), Some(80.0), 30.0),
        Throttle::Limited
    );
    assert_eq!(throttle(None, None, None, 99.0), Throttle::None);
}

fn sample(name: &str, pct: f32) -> EngineSample {
    let (pid, kind) = gpu_instance(name).unwrap();
    EngineSample {
        pid,
        luid: crate::gpu_luid(name).unwrap(),
        kind,
        pct,
    }
}

#[test]
fn gpu_load_is_the_busiest_type_of_per_type_sums_clamped_at_100() {
    let samples = vec![
        sample(
            "pid_1234_luid_0x00000000_0x0000D1F5_phys_0_eng_0_engtype_3D",
            30.0,
        ),
        sample(
            "pid_1234_luid_0x00000000_0x0000D1F5_phys_0_eng_1_engtype_3D",
            25.0,
        ),
        sample(
            "pid_1234_luid_0x00000000_0x0000D1F5_phys_0_eng_3_engtype_VideoDecode",
            40.0,
        ),
        sample(
            "pid_77_luid_0x00000000_0x0000D1F5_phys_0_eng_0_engtype_3D",
            70.0,
        ),
        sample(
            "pid_0_luid_0x00000000_0x0000D1F5_phys_0_eng_5_engtype_Copy",
            1.0,
        ),
        sample(
            "pid_9_luid_0x00000000_0x0000D1F5_phys_0_eng_5_engtype_Copy",
            0.0,
        ),
    ];
    let engines = engine_sums(samples.iter());
    assert_eq!(engines[0].kind, "3D");
    assert_eq!(engines[0].pct, 100.0, "125 % clamps to 100");
    assert_eq!(busiest(&engines), 100.0);
    let procs = per_process(&samples);
    assert_eq!(procs.len(), 2, "pid 0 and an idle process are left out");
    assert_eq!((procs[0].pid, procs[0].total_pct), (77, 70.0));
    assert_eq!(
        (procs[1].pid, procs[1].total_pct),
        (1234, 55.0),
        "max(3D 55, decode 40)"
    );
    assert_eq!(
        gpu_instance("pid_1234_luid_0x00000000_0x0000D1F5_phys_0_eng_3_engtype_VideoDecode"),
        Some((1234, "VideoDecode".to_owned()))
    );
}

#[test]
fn interface_rules_keep_hardware_links_only() {
    assert!(is_shown(true, false, 71));
    assert!(!is_shown(true, true, 6), "a filter driver");
    assert!(!is_shown(false, false, 6), "software");
    assert!(!is_shown(true, false, 24), "loopback");
    assert_eq!(if_kind(71), IfKind::Wifi);
    assert_eq!(if_kind(6), IfKind::Ethernet);
    assert_eq!(if_kind(243), IfKind::Cellular);
    assert_eq!(if_kind(53), IfKind::Vpn);
    assert_eq!(if_kind(1), IfKind::Other);
}

#[test]
fn names_and_addresses_read_plainly() {
    assert_eq!(
        guid_text(
            0x6F1E_0A21,
            0x3C7B,
            0x4D55,
            [0x9A, 0x0E, 0x1B, 0x2C, 0x3D, 0x4E, 0x5F, 0x60]
        ),
        "{6F1E0A21-3C7B-4D55-9A0E-1B2C3D4E5F60}"
    );
    assert_eq!(dos_path(r"\??\C:\pagefile.sys"), r"C:\pagefile.sys");
    assert_eq!(dos_path(r"D:\swap"), r"D:\swap");
    assert_eq!(
        mac_text(&[0xAA, 0xBB, 0, 1]).as_deref(),
        Some("AA:BB:00:01")
    );
    assert_eq!(mac_text(&[0, 0]), None);
    assert_eq!(mac_text(&[]), None);
}
