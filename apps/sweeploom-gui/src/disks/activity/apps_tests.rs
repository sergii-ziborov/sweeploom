//! The Apps pane: the rate over the last minute, the top list and the footer words.

use std::time::{Duration, UNIX_EPOCH};

use sweeploom_core::{NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot};
use sweeploom_process::ProcessSnapshotSet;

use super::*;
use crate::app::for_tests;

const NOW_MS: u64 = 1_796_904_000_000;

fn sample(at_s: u64, bytes: u64) -> IoSample {
    IoSample {
        at_unix_ms: at_s * 1000,
        read: bytes,
        write: 0,
    }
}

fn process(pid: u32, name: &str, read: u64) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(UNIX_EPOCH)),
        pid,
        parent: None,
        name: name.into(),
        exe: None,
        cwd: None,
        command: Vec::new(),
        started_at: None,
        runtime: Duration::ZERO,
        rss_bytes: 1,
        virtual_bytes: 1,
        cpu_percent: 0.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: read,
        disk_write_delta: 0,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}

/// An app whose history holds `seconds` one-second samples, the busiest `per_second` bytes each.
fn app_with(procs: &[(&str, u64)], seconds: u64) -> SweepLoomApp {
    let mut app = for_tests();
    let list: Vec<ProcessSnapshot> = procs
        .iter()
        .enumerate()
        .map(|(i, (name, read))| process(i as u32 + 1, name, *read))
        .collect();
    for second in 0..seconds {
        let at = UNIX_EPOCH + Duration::from_millis(NOW_MS - (seconds - 1 - second) * 1000);
        app.history.record(&list, at);
    }
    app.snapshot = Some(ProcessSnapshotSet {
        captured_at: std::time::SystemTime::now(),
        processes: list,
        memory: Default::default(),
        cpu: Default::default(),
        total_rss_bytes: 0,
    });
    app
}

#[test]
fn the_rate_is_the_bytes_of_the_window_over_its_span() {
    let steady: Vec<IoSample> = (0..60)
        .map(|s| sample(1_796_904_000 - 59 + s, 1_000))
        .collect();
    let rate = window_rate(&steady, NOW_MS).unwrap();
    assert!((rate - 1_000.0).abs() < 1.0, "{rate}");
    assert_eq!(window_rate(&[], NOW_MS), None);
    let old = [sample(1_796_904_000 - 120, 5_000)];
    assert_eq!(window_rate(&old, NOW_MS), None, "outside the last minute");
    let one = [sample(1_796_904_000, 2_000)];
    assert_eq!(
        window_rate(&one, NOW_MS),
        Some(2_000.0),
        "one sample counts as one second"
    );
}

#[test]
fn a_burst_inside_the_minute_is_averaged_over_what_was_seen() {
    let samples: Vec<IoSample> = (0..10)
        .map(|s| sample(1_796_904_000 - 9 + s, 10_000))
        .collect();
    let rate = window_rate(&samples, NOW_MS).unwrap();
    assert!(
        (rate - 10_000.0).abs() < 1.0,
        "10 s of history, not 60: {rate}"
    );
}

#[test]
fn the_list_is_busiest_first_with_idle_processes_left_out() {
    let app = app_with(
        &[
            ("quiet.exe", 10),
            ("cargo.exe", 80_000_000),
            ("idle.exe", 0),
            ("code.exe", 2_000_000),
        ],
        20,
    );
    let rows = rows(&app, NOW_MS);
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["cargo.exe", "code.exe", "quiet.exe"]);
    assert!((rows[0].rate - 80_000_000.0).abs() < 1_000.0);
    assert_eq!(rows[0].spark.len(), 20);
    assert!(rows[0].session.is_none());
}

#[test]
fn only_the_top_twenty_are_kept() {
    let names: Vec<String> = (0..30).map(|i| format!("p{i}.exe")).collect();
    let procs: Vec<(&str, u64)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), 1_000 + i as u64))
        .collect();
    let rows = rows(&app_with(&procs, 5), NOW_MS);
    assert_eq!(rows.len(), 20);
    assert_eq!(rows[0].name, "p29.exe");
}

#[test]
fn no_snapshot_means_an_empty_list() {
    let mut app = for_tests();
    app.snapshot = None;
    assert!(rows(&app, NOW_MS).is_empty());
}

#[test]
fn the_footer_says_all_drives_in_each_platforms_words() {
    let windows = caption(Os::Windows, Range::Live);
    assert!(windows.starts_with(
        "All drives. Windows counts every read and write an app makes, including cached reads;"
    ));
    assert!(windows.ends_with("which drive."));
    assert_eq!(
        caption(Os::Linux, Range::Live),
        "All drives, storage-layer bytes."
    );
    assert_eq!(caption(Os::Mac, Range::Live), "All drives.");
    assert!(caption(Os::Mac, Range::Day).ends_with("Last 60 s only: app history is not stored."));
}
