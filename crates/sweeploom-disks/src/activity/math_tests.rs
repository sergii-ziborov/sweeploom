use super::*;

fn windows_pair() -> (Counters, Counters) {
    // The read-only probe of this machine, two reads 2.01 s apart (addendum 1.1).
    let prev = Counters {
        clock_100ns: 1_000_000_000,
        read_bytes: 5_000_000,
        write_bytes: 9_000_000,
        reads: 1000,
        writes: 5000,
        read_time_100ns: Some(1_000_000),
        write_time_100ns: Some(5_000_000),
        idle_100ns: Some(900_000_000),
        ..Counters::default()
    };
    let next = Counters {
        clock_100ns: prev.clock_100ns + 20_148_707,
        read_bytes: prev.read_bytes + 16_384,
        write_bytes: prev.write_bytes + 1_100_000,
        reads: prev.reads + 2,
        writes: prev.writes + 68,
        read_time_100ns: Some(1_000_000 + 2_935),
        write_time_100ns: Some(5_000_000 + 133_101),
        idle_100ns: Some(900_000_000 + 19_875_330),
        in_flight: Some(0),
        ..prev.clone()
    };
    (prev, next)
}

#[test]
fn the_probe_numbers_give_the_documented_rates() {
    let (prev, next) = windows_pair();
    let rates = rates(&prev, &next).unwrap();
    assert!(
        (rates.busy_pct.unwrap() - 1.36).abs() < 0.05,
        "{:?}",
        rates.busy_pct
    );
    assert!((rates.read_ms.unwrap() - 0.147).abs() < 0.001);
    assert!((rates.write_ms.unwrap() - 0.196).abs() < 0.001);
    assert!((rates.queue.unwrap() - 0.0067).abs() < 0.0002);
    assert!((rates.secs - 2.01).abs() < 0.01);
    assert!((rates.write_bps - 1_100_000.0 / 2.0148707).abs() < 1.0);
    assert_eq!((rates.in_flight, rates.reads_ps.round()), (Some(0), 1.0));
}

#[test]
fn a_u32_request_counter_wrap_is_a_small_forward_step() {
    let (mut prev, mut next) = windows_pair();
    prev.reads = u64::from(u32::MAX) - 5;
    next.reads = 10;
    let rates = rates(&prev, &next).unwrap();
    assert!((f64::from(rates.reads_ps) * f64::from(rates.secs) - 16.0).abs() < 0.01);
    // A 64-bit counter that went down is a reset.
    prev.reads = u64::from(u32::MAX) + 50;
    assert!(super::rates(&prev, &next).is_none());
}

#[test]
fn bytes_going_down_or_a_stuck_clock_drop_the_interval() {
    let (prev, next) = windows_pair();
    let mut reset = next.clone();
    reset.read_bytes = 1;
    assert!(rates(&prev, &reset).is_none());
    reset = next.clone();
    reset.write_bytes = 0;
    assert!(rates(&prev, &reset).is_none());
    reset = next.clone();
    reset.clock_100ns = prev.clock_100ns;
    assert!(rates(&prev, &reset).is_none());
    reset.clock_100ns = prev.clock_100ns - 1;
    assert!(rates(&prev, &reset).is_none());
}

#[test]
fn linux_busy_comes_from_io_ticks_and_the_queue_from_weighted_milliseconds() {
    let prev = Counters {
        clock_100ns: 0,
        busy_ms: Some(10_000),
        weighted_ms: Some(40_000),
        ..Counters::default()
    };
    let next = Counters {
        clock_100ns: 20_000_000,
        busy_ms: Some(10_500),
        weighted_ms: Some(40_300),
        reads: 50,
        read_time_100ns: None,
        ..prev.clone()
    };
    let rates = rates(&prev, &next).unwrap();
    assert!((rates.busy_pct.unwrap() - 25.0).abs() < 0.01);
    assert!(
        (rates.queue.unwrap() - 0.15).abs() < 0.001,
        "300 ms over 2000 ms"
    );
    assert_eq!(rates.read_ms, None, "no per-request time without it");
    let (a, b) = (
        Counters::default(),
        Counters {
            clock_100ns: 10,
            ..Counters::default()
        },
    );
    let bare = super::rates(&a, &b).unwrap();
    assert!(bare.busy_pct.is_none() && bare.queue.is_none());
}

#[test]
fn busy_is_clamped_to_a_percentage() {
    let (prev, mut next) = windows_pair();
    next.idle_100ns = Some(prev.idle_100ns.unwrap() + 30_000_000);
    assert_eq!(rates(&prev, &next).unwrap().busy_pct, Some(0.0));
    next.idle_100ns = Some(prev.idle_100ns.unwrap());
    assert_eq!(rates(&prev, &next).unwrap().busy_pct, Some(100.0));
}

fn full_point() -> DiskPoint {
    DiskPoint {
        at: 1_796_904_000,
        secs: 60,
        flags: FLAG_SPREAD,
        temp_c: -5,
        read: 123_456_789_012,
        write: 987_654_321,
        busy_permille: 731,
        busy_max_permille: 1000,
        resp_us: 4_200,
        requests: 88_000,
        queue_x100: 215,
    }
}

#[test]
fn records_round_trip_and_never_panic_on_any_bytes() {
    let point = full_point();
    let mut bytes = [0xAA; DiskPoint::SIZE];
    point.write(&mut bytes);
    assert_eq!(DiskPoint::read(&bytes), point);
    assert_eq!(&bytes[38..], [0, 0]);
    let volume = VolumePoint {
        at: 7,
        used: u64::MAX - 1,
        total: u64::MAX,
    };
    let mut vbytes = [0xAA; VolumePoint::SIZE];
    volume.write(&mut vbytes);
    assert_eq!(VolumePoint::read(&vbytes), volume);
    let _ = DiskPoint::read(&[0xFF; DiskPoint::SIZE]);
    let _ = VolumePoint::read(&[0xFF; VolumePoint::SIZE]);
    assert_eq!(
        (
            DiskPoint::SIZE,
            DiskPoint::KIND,
            VolumePoint::SIZE,
            VolumePoint::KIND
        ),
        (40, 2, 24, 3)
    );
}

#[test]
fn folding_weights_busy_by_seconds_and_response_by_requests() {
    let mut a = DiskPoint {
        secs: 30,
        busy_permille: 100,
        busy_max_permille: 400,
        resp_us: 1000,
        requests: 100,
        read: 10,
        write: 20,
        temp_c: NO_TEMP,
        queue_x100: 50,
        ..DiskPoint::default()
    };
    let b = DiskPoint {
        secs: 10,
        busy_permille: 500,
        busy_max_permille: 900,
        resp_us: 5000,
        requests: 300,
        read: 1,
        write: 2,
        temp_c: 41,
        queue_x100: 150,
        ..DiskPoint::default()
    };
    a.fold(&b);
    assert_eq!((a.secs, a.read, a.write, a.requests), (40, 11, 22, 400));
    assert_eq!(a.busy_permille, 200, "(100*30 + 500*10) / 40");
    assert_eq!(a.busy_max_permille, 900);
    assert_eq!(a.resp_us, 4000, "(1000*100 + 5000*300) / 400");
    assert_eq!((a.queue_x100, a.temp_c), (75, 41));
    let mut hot = a;
    hot.fold(&DiskPoint {
        secs: 1,
        temp_c: NO_TEMP,
        ..DiskPoint::default()
    });
    assert_eq!(
        hot.temp_c, 41,
        "a missing temperature never erases a known one"
    );
    assert_eq!(DiskPoint::empty_at(60).temp_c, NO_TEMP);
}

#[test]
fn a_part_scales_the_additive_fields_and_keeps_the_averages() {
    let point = DiskPoint {
        secs: 90,
        read: 900,
        write: 90,
        requests: 9,
        busy_permille: 300,
        ..DiskPoint::default()
    };
    let part = point.part(120, 30);
    assert_eq!(
        (part.at, part.secs, part.read, part.write, part.requests),
        (120, 30, 300, 30, 3)
    );
    assert_eq!(part.busy_permille, 300);
    let mut spread = part;
    spread.set_spread();
    assert_eq!(spread.flags & FLAG_SPREAD, FLAG_SPREAD);
}

#[test]
fn a_live_point_carries_the_interval_totals() {
    let (prev, next) = windows_pair();
    let point = point_from(&rates(&prev, &next).unwrap(), 5000, Some(41));
    assert_eq!((point.at, point.secs, point.temp_c), (5000, 2, 41));
    assert_eq!(point.write, 1_100_000);
    assert_eq!(point.requests, 70);
    assert_eq!(point.busy_permille, 14);
    assert!(
        (190..=200).contains(&point.resp_us),
        "request-weighted: {}",
        point.resp_us
    );
    assert_eq!(
        point_from(&rates(&prev, &next).unwrap(), 1, None).temp_c,
        NO_TEMP
    );
}

#[test]
fn volume_points_keep_the_newest_reading() {
    let mut hour = VolumePoint::empty_at(3600);
    assert_eq!(hour.covered(), 0);
    hour.fold(&VolumePoint {
        at: 3600,
        used: 5,
        total: 10,
    });
    hour.fold(&VolumePoint {
        at: 3601,
        used: 6,
        total: 10,
    });
    hour.fold(&VolumePoint {
        at: 3602,
        used: 0,
        total: 0,
    });
    assert_eq!((hour.used, hour.total, hour.covered()), (6, 10, 1));
}
