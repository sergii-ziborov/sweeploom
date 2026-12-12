//! Tests of the settings files, the rules for targets, ids, progress and the sentences.

use std::time::{Duration, Instant};

use sweeploom_drivesync::{Progress, ReviewReason, SyncError};

use super::config_io::{self, LastRun, Log, Status};
use super::config_rules::{default_target, new_id, new_marker, overlaps, problem, rel_problem};
use super::fake::{self};
use super::tests_state::scratch;
use super::ui_drive::{num, review_text};
use super::worker::{Rate, Running, due, message};

#[test]
fn settings_round_trip_atomically_and_leave_no_temp_file() {
    let dir = scratch("cfg");
    let path = dir.join("drive-sync.json");
    config_io::save(&path, &fake::config()).unwrap();
    let loaded = config_io::load(&path);
    assert!(!loaded.damaged);
    assert_eq!(loaded.config, fake::config());
    assert!(!dir.join("drive-sync.json.tmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_file_starts_empty_and_a_damaged_one_is_renamed() {
    let dir = scratch("bad");
    let path = dir.join("drive-sync.json");
    let loaded = config_io::load(&path);
    assert!(loaded.config.drives.is_empty() && !loaded.damaged);
    std::fs::write(&path, b"{ not json").unwrap();
    let loaded = config_io::load(&path);
    assert!(loaded.damaged && loaded.config.drives.is_empty());
    assert!(!path.exists() && dir.join("drive-sync.json.bad").exists());
    std::fs::write(&path, br#"{"version": 9, "drives": []}"#).unwrap();
    assert!(
        config_io::load(&path).damaged,
        "an unknown version is renamed too"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn last_run(job: &str, files: usize) -> LastRun {
    LastRun {
        job: job.to_owned(),
        name: job.to_owned(),
        finished_ms: 5,
        status: Status::Done,
        detail: String::new(),
        files,
        bytes: 1,
        archived: 0,
        conflicts: 0,
        skipped: 0,
        errors: Vec::new(),
        archive_dir: None,
    }
}

#[test]
fn the_per_pc_guid_cache_and_the_last_runs_round_trip() {
    let dir = scratch("local");
    let local = dir.join("drive-sync.local.json");
    let guids = [("d-1".to_owned(), "\\\\?\\Volume{x}\\".to_owned())].into();
    config_io::save_guids(&local, &guids).unwrap();
    assert_eq!(config_io::load_guids(&local), guids);
    assert!(config_io::load_guids(&dir.join("none.json")).is_empty());
    let mut all = vec![last_run("a", 1), last_run("b", 2)];
    config_io::merge_last(&mut all, last_run("a", 9));
    let seen: Vec<_> = all.iter().map(|r| (r.job.as_str(), r.files)).collect();
    assert_eq!(seen, [("b", 2), ("a", 9)]);
    config_io::save_last(&dir, "d-1", &all).unwrap();
    assert_eq!(config_io::load_last(&dir, "d-1"), all);
    assert!(config_io::load_last(&dir, "d-2").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_lines_carry_a_utc_stamp_and_the_file_rotates() {
    assert_eq!(config_io::stamp(0), "1970-01-01 00:00:00Z");
    assert_eq!(config_io::stamp(951_782_400_000), "2000-02-29 00:00:00Z");
    assert_eq!(config_io::stamp(1_765_300_000_000), "2025-12-09 17:06:40Z");
    let dir = scratch("log");
    let path = dir.join("logs").join("drive-sync.log");
    let log = Log::new(Some(path.clone()));
    log.line("run start\r\ndrive=KEY");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 1, "a line never spans two lines");
    assert!(text.contains("run start  drive=KEY"));
    std::fs::write(&path, vec![b'x'; 2 * 1024 * 1024]).unwrap();
    log.line("after rotation");
    assert!(dir.join("logs").join("drive-sync.log.1").exists());
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("after rotation")
    );
    Log::new(None).line("nowhere");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_roots_and_targets_are_refused_with_a_reason() {
    let bad = [
        "",
        ".",
        "..\\x",
        "C:\\x",
        "\\x",
        "/x",
        ".sweeploom-sync",
        "CON",
        "aux.txt",
        "x.",
    ];
    for text in bad.into_iter().chain(["a b ", "a<b", "a/../b"]) {
        assert!(rel_problem(text).is_some(), "{text:?} must be refused");
    }
    for good in [
        "Work",
        "SweepLoom Sync",
        "a\\b\\c",
        "Documents (2)",
        "na\u{ef}ve",
    ] {
        assert_eq!(rel_problem(good), None, "{good:?} is fine");
    }
    assert!(rel_problem(&"a/".repeat(9)).is_some(), "more than 8 levels");
    assert!(
        rel_problem(&"x".repeat(201)).is_some(),
        "more than 200 characters"
    );
}

#[test]
fn targets_on_one_drive_must_be_disjoint_and_defaults_avoid_clashes() {
    assert!(overlaps("Work", "work\\raw") && overlaps("Work\\Raw", "WORK") && overlaps("a", "a"));
    assert!(!overlaps("Work", "Workshop") && !overlaps("a\\b", "a\\c"));
    let docs = std::path::Path::new("C:\\Users\\me\\Documents");
    assert_eq!(default_target(docs, &[]), "Documents");
    assert_eq!(default_target(docs, &["Documents"]), "Documents (2)");
    assert_eq!(
        default_target(docs, &["Documents", "documents (2)"]),
        "Documents (3)"
    );
    let mut drive = fake::config().drives.remove(0);
    assert_eq!(problem(&drive), None);
    drive.jobs[1].target = "work\\raw".to_owned();
    assert!(problem(&drive).unwrap().contains("share a folder"));
    drive.jobs[1].target = "Pictures".to_owned();
    drive.root_dir = "..\\x".to_owned();
    assert!(problem(&drive).unwrap().starts_with("Folder on the drive"));
}

#[test]
fn ids_and_markers_look_right_and_differ() {
    let (a, b) = (new_id('d'), new_id('d'));
    assert!(a.starts_with("d-") && a.len() == 10 && a != b);
    let marker = new_marker();
    assert_eq!(marker.len(), 36);
    assert_eq!(marker.matches('-').count(), 4);
    assert!(matches!(marker.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    assert_ne!(marker, new_marker());
}

#[test]
fn progress_is_throttled_to_four_a_second() {
    let now = Instant::now();
    assert!(due(None, now));
    assert!(!due(Some(now), now + Duration::from_millis(100)));
    assert!(due(Some(now), now + Duration::from_millis(250)));
    let mut rate = Rate::default();
    rate.sample(0, now);
    assert_eq!(rate.text(1000), "");
    rate.sample(10 * 1024 * 1024, now + Duration::from_secs(1));
    let soon = rate.text(60 * 1024 * 1024);
    assert!(soon.contains("/s") && soon.contains(" s"), "{soon}");
    assert!(rate.text(10 * 1024 * 1024 * 200).contains("min"));
}

#[test]
fn running_percent_uses_bytes_then_files() {
    let run = |files_done, files_total, bytes_done, bytes_total| Running {
        drive: "d".into(),
        job: "j".into(),
        progress: Progress {
            files_done,
            files_total,
            bytes_done,
            bytes_total,
            current: None,
        },
    };
    assert_eq!(run(1, 4, 50, 200).pct(), 25);
    assert_eq!(run(1, 4, 0, 0).pct(), 25);
    assert_eq!(run(0, 0, 0, 0).pct(), 0);
    assert_eq!(run(0, 0, 900, 200).pct(), 100);
}

#[test]
fn errors_become_one_sentence_without_raw_os_text() {
    assert!(message(&SyncError::NotBuilt).contains("not available"));
    assert!(message(&SyncError::SourceMissing).contains("Nothing was changed"));
    let io = SyncError::Io(std::io::Error::other("os error 5 at C:\\secret"));
    assert!(!message(&io).contains("secret"));
    assert_eq!(num(1204), "1,204");
    assert_eq!(num(7), "7");
    assert_eq!(num(1_000_000), "1,000,000");
}

#[test]
fn review_reasons_read_as_sentences() {
    let many = ReviewReason::ManyDeletes {
        files: 412,
        pct: 38,
    };
    assert_eq!(
        review_text(&many),
        "Review needed: 412 files would be deleted (38%)."
    );
    assert!(review_text(&ReviewReason::FirstMirror).contains("first Mirror"));
    assert!(review_text(&ReviewReason::EmptySource).contains("empty"));
}
