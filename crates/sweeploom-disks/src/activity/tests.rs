//! Tests of the three counter readers: the Windows record, the Linux `diskstats` lines and the macOS
//! grouping. The parsers are pure, so they run on every platform.

use super::super::{Counters, rates};
use super::super::{linux, macos};
use super::*;

const RECORD: &[u8] = include_bytes!("fixtures/disk_performance.bin");

fn record(fields: &[(usize, i64)]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 88];
    for (at, value) in fields {
        let width = if (40..56).contains(at) || *at == 64 {
            4
        } else {
            8
        };
        bytes[*at..*at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    bytes
}

#[test]
fn the_probe_record_parses_into_counters() {
    assert_eq!(RECORD.len(), 88);
    let (number, counters) = parse_performance(RECORD).expect("a real record parses");
    assert!(number < 64);
    assert!(counters.clock_100ns > 100_000_000_000_000_000, "a FILETIME");
    assert!(counters.idle_100ns.is_some() && counters.in_flight.is_some());
    assert!(counters.read_bytes > 0 || counters.write_bytes > 0);
}

#[test]
fn every_field_comes_from_its_offset() {
    let bytes = record(&[
        (0, 1_000),
        (8, 2_000),
        (16, 30),
        (24, 40),
        (32, 50),
        (40, 6),
        (44, 7),
        (48, 8),
        (56, 9_000),
        (64, 3),
    ]);
    let (number, c) = parse_performance(&bytes).unwrap();
    assert_eq!(number, 3);
    assert_eq!(
        (c.read_bytes, c.write_bytes, c.reads, c.writes),
        (1_000, 2_000, 6, 7)
    );
    assert_eq!(
        (c.read_time_100ns, c.write_time_100ns, c.idle_100ns),
        (Some(30), Some(40), Some(50))
    );
    assert_eq!((c.clock_100ns, c.in_flight), (9_000, Some(8)));
}

#[test]
fn a_short_or_negative_record_never_panics() {
    assert!(matches!(
        parse_performance(&[0; 10]),
        Err(DiskError::Parse(_))
    ));
    let negative = record(&[(0, -5), (56, -1)]);
    let (_, c) = parse_performance(&negative).unwrap();
    assert_eq!((c.read_bytes, c.clock_100ns), (0, 0));
}

#[test]
fn two_probe_reads_give_the_probe_rates() {
    let first = record(&[(56, 1_000_000_000), (32, 900_000_000), (40, 10), (44, 100)]);
    let second = record(&[
        (56, 1_000_000_000 + 20_148_707),
        (32, 900_000_000 + 19_875_330),
        (40, 12),
        (44, 168),
        (16, 2_935),
        (24, 133_101),
        (0, 4_096),
        (8, 1_000_000),
    ]);
    let (a, b) = (
        parse_performance(&first).unwrap().1,
        parse_performance(&second).unwrap().1,
    );
    let rates = rates(&a, &b).unwrap();
    assert!((rates.busy_pct.unwrap() - 1.36).abs() < 0.05);
    assert!((rates.read_ms.unwrap() - 0.147).abs() < 0.001);
    assert!((rates.write_ms.unwrap() - 0.196).abs() < 0.001);
}

#[test]
fn the_scan_stops_after_eight_misses_in_a_row() {
    let present = [0_u32, 1, 5];
    let mut tried = Vec::new();
    let found = scan_numbers(|n| {
        tried.push(n);
        present.contains(&n)
    });
    assert_eq!(found, [0, 1, 5]);
    assert_eq!(tried.last(), Some(&13), "five found, then 6..=13 miss");
    let mut count = 0;
    assert!(
        scan_numbers(|_| {
            count += 1;
            false
        })
        .is_empty()
    );
    assert_eq!(count, 8, "a machine without disks costs eight tries");
    assert_eq!(scan_numbers(|_| true).len(), 64, "the limit is 64 numbers");
}

#[test]
fn the_unit_struct_is_a_counter_source_everywhere() {
    let mut source = WinCounters;
    let _ = source.devices();
    let _ = source.read();
}

fn fixture(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/activity/fixtures")
        .join(name);
    std::fs::read_to_string(path).expect("fixture")
}

fn names(list: &[(String, Counters)]) -> Vec<&str> {
    list.iter().map(|(name, _)| name.as_str()).collect()
}

#[test]
fn diskstats_lines_of_11_15_17_and_20_fields_all_parse() {
    for (file, expect) in [
        ("diskstats_11.txt", 3),
        ("diskstats_15.txt", 3),
        ("diskstats_17.txt", 3),
        ("diskstats_20.txt", 4),
    ] {
        let list = linux::parse_diskstats(&fixture(file), 7);
        assert_eq!(list.len(), expect, "{file}: {:?}", names(&list));
        assert!(list.iter().all(|(_, c)| c.clock_100ns == 7));
    }
}

#[test]
fn sectors_are_512_bytes_and_times_are_milliseconds() {
    let list = linux::parse_diskstats(&fixture("diskstats_11.txt"), 0);
    let sda = &list.iter().find(|(name, _)| name == "sda").unwrap().1;
    assert_eq!(sda.read_bytes, 394_250 * 512);
    assert_eq!(sda.write_bytes, 812_344 * 512);
    assert_eq!((sda.reads, sda.writes), (4_812, 9_320));
    assert_eq!(sda.read_time_100ns, Some(2_210 * 10_000));
    assert_eq!(sda.write_time_100ns, Some(18_890 * 10_000));
    assert_eq!((sda.busy_ms, sda.weighted_ms), (Some(6_120), Some(21_100)));
    assert_eq!(sda.in_flight, Some(0));
}

#[test]
fn only_whole_disks_survive_the_name_filter() {
    let sys_block: Vec<String> = ["sda", "nvme0n1", "loop0", "dm-0", "md0", "mmcblk0", "sr0"]
        .map(String::from)
        .to_vec();
    for file in ["diskstats_11.txt", "diskstats_15.txt", "diskstats_17.txt"] {
        let kept = linux::whole_disks(linux::parse_diskstats(&fixture(file), 0), &sys_block);
        let kept_names = names(&kept);
        assert!(
            kept_names.iter().all(|n| matches!(*n, "sda" | "nvme0n1")),
            "{file}: {kept_names:?}"
        );
        assert!(kept_names.contains(&"sda"), "{file}");
    }
    let kept = linux::whole_disks(
        linux::parse_diskstats(&fixture("diskstats_20.txt"), 0),
        &sys_block,
    );
    assert_eq!(names(&kept), ["nvme0n1", "mmcblk0"]);
    assert!(!linux::may_be_disk("zram0") && !linux::may_be_disk("fd0"));
    assert!(linux::may_be_disk("vda") && linux::may_be_disk("xvda"));
}

#[test]
fn linux_counters_feed_the_rates() {
    let first = linux::parse_diskstats(&fixture("diskstats_11.txt"), 0);
    let mut later = first[0].1.clone();
    later.clock_100ns = 20_000_000;
    later.read_bytes += 4_096_000;
    later.busy_ms = later.busy_ms.map(|ms| ms + 1_000);
    later.weighted_ms = later.weighted_ms.map(|ms| ms + 2_000);
    later.read_time_100ns = later.read_time_100ns.map(|t| t + 10_000_000);
    later.write_time_100ns = later.write_time_100ns.map(|t| t + 10_000_000);
    let rates = rates(&first[0].1, &later).unwrap();
    assert!((rates.read_bps - 2_048_000.0).abs() < 1.0);
    assert!((rates.busy_pct.unwrap() - 50.0).abs() < 0.01);
    assert!((rates.queue.unwrap() - 1.0).abs() < 0.01);
}

#[test]
fn bsd_names_group_into_whole_disks() {
    assert_eq!(macos::whole_disk("disk3s1s1").as_deref(), Some("disk3"));
    assert_eq!(
        macos::whole_disk("/dev/disk10s2").as_deref(),
        Some("disk10")
    );
    assert_eq!(macos::whole_disk("disk0").as_deref(), Some("disk0"));
    for bad in ["", "disks1", "sda", "/dev/rdisk1", "disk"] {
        assert_eq!(macos::whole_disk(bad), None, "{bad:?}");
    }
}

#[test]
fn the_volumes_of_one_container_count_once() {
    let volumes = [
        ("disk3s1s1".to_owned(), 500, 80),
        ("disk3s5".to_owned(), 500, 80),
        ("disk3s6".to_owned(), 500, 81),
        ("disk5s1".to_owned(), 7, 9),
        ("not-a-disk".to_owned(), 1, 1),
    ];
    assert_eq!(
        macos::group(&volumes),
        [("disk3".to_owned(), 500, 81), ("disk5".to_owned(), 7, 9)]
    );
}

/// Reads the real counters of Disk 0 once. Run by hand: `cargo test -- --ignored live_disk_zero`.
#[cfg(windows)]
#[test]
#[ignore = "touches the real Disk 0 (read-only counters)"]
fn live_disk_zero_answers_without_admin() {
    let bytes = super::ffi::query(0).expect("Disk 0 answers a query handle");
    let (number, counters) = parse_performance(&bytes).unwrap();
    assert_eq!(number, 0);
    assert!(counters.clock_100ns > 0);
}
