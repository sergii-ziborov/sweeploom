use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use sweeploom_storage::DiskUsage;

use super::*;
use crate::path_exists::ExistsCache;
use crate::scan_history::{Basis, Source};

const HOUR_MS: u64 = 3_600_000;

fn usage(bytes: u64) -> DiskUsage {
    DiskUsage {
        bytes,
        logical_bytes: bytes,
        files: 1,
        complete: true,
        ..Default::default()
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sweeploom-largest-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_deleted_folder_leaves_the_largest_locations() {
    let kept = scratch("kept");
    let gone = std::env::temp_dir().join(format!("sweeploom-largest-gone-{}", std::process::id()));
    let mut app = crate::app::for_tests();
    app.scan_history.record_batch(
        Source::Explorer,
        vec![
            (gone.clone(), usage(61_000_000_000), Basis::Allocated),
            (kept.clone(), usage(2_000_000_000), Basis::Allocated),
        ],
        10 * HOUR_MS,
    );
    let places = largest(&app, 3);
    let paths: Vec<_> = places.iter().map(|place| place.path.as_str()).collect();
    assert_eq!(paths, [kept.display().to_string()]);
    assert!(!paths.iter().any(|path| *path == gone.display().to_string()));
    std::fs::remove_dir_all(&kept).unwrap();
}

#[test]
fn rows_say_how_old_the_measurement_is() {
    let kept = scratch("age");
    let mut app = crate::app::for_tests();
    app.scan_history.record_batch(
        Source::Explorer,
        vec![(kept.clone(), usage(5_000_000), Basis::Allocated)],
        10 * HOUR_MS,
    );
    let places = largest(&app, 3);
    assert_eq!(places[0].measured_at, Some(10 * HOUR_MS));
    let hover = places[0].hover(13 * HOUR_MS);
    assert!(hover.starts_with(&kept.display().to_string()), "{hover}");
    assert!(hover.ends_with("measured 3 h ago"), "{hover}");
    assert!(places[0].hover(10 * HOUR_MS).ends_with("measured just now"));
    let unmeasured = Place {
        measured_at: None,
        ..places.into_iter().next().unwrap()
    };
    assert!(!unmeasured.hover(0).contains("measured"));
    std::fs::remove_dir_all(&kept).unwrap();
}

static STATS: AtomicUsize = AtomicUsize::new(0);

fn counted(path: &Path) -> bool {
    STATS.fetch_add(1, Ordering::SeqCst);
    path.exists()
}

#[test]
fn the_existence_check_is_cached_across_frames() {
    let first = scratch("cache-a");
    let second = scratch("cache-b");
    let mut app = crate::app::for_tests();
    app.scan_history.exists = ExistsCache::with_probe(counted);
    app.scan_history.record_batch(
        Source::Explorer,
        vec![
            (first.clone(), usage(9_000_000), Basis::Allocated),
            (second.clone(), usage(8_000_000), Basis::Allocated),
        ],
        HOUR_MS,
    );
    let before = STATS.load(Ordering::SeqCst);
    for _frame in 0..60 {
        assert_eq!(largest(&app, 3).len(), 2);
    }
    assert_eq!(
        STATS.load(Ordering::SeqCst) - before,
        2,
        "one stat per path, not per frame"
    );
    std::fs::remove_dir_all(&first).unwrap();
    std::fs::remove_dir_all(&second).unwrap();
}

#[test]
fn tool_reported_keys_are_not_file_paths_and_stay() {
    let mut app = crate::app::for_tests();
    app.scan_history.record_batch(
        Source::Native,
        vec![(
            PathBuf::from("local/Model/llama"),
            usage(7_000_000_000),
            Basis::Native,
        )],
        HOUR_MS,
    );
    let places = largest(&app, 3);
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].bytes, 7_000_000_000);
}
