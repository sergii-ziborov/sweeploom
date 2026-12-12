//! The ring files: round trip, damage, prune, and the instance lock.

use std::fs;
use std::time::{Duration, SystemTime};

use sweeploom_disks::activity::fake::fake_history;
use sweeploom_history::ringfile::series_file;

use super::*;
use crate::disks::activity::tests::scratch;

fn some_disk() -> (String, Tiered<DiskPoint>) {
    fake_history().remove(0)
}

fn touch_old(path: &Path, days: u64) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
        .unwrap();
}

#[test]
fn the_rings_survive_a_round_trip_and_the_fast_ring_is_not_kept() {
    let dir = scratch("store-round");
    let store = Store::open(dir.clone(), 1, &|_| false);
    assert!(!store.is_memory_only());
    let (key, tiered) = some_disk();
    store.save_disk(&key, &tiered).unwrap();
    let back = store.load_disk(&key);
    assert_eq!(back.minute, tiered.minute);
    assert_eq!(back.hour, tiered.hour);
    assert!(back.fast.is_empty());
    assert!(store.load_disk("another disk").hour.is_empty());
    store.release();
    assert!(!dir.join(".lock").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_metrics_folder_stays_small_and_a_damaged_file_is_replaced_not_fatal() {
    let dir = scratch("store-size");
    let store = Store::open(dir.clone(), 1, &|_| false);
    for (key, tiered) in fake_history() {
        store.save_disk(&key, &tiered).unwrap();
    }
    let bytes: u64 = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.metadata().unwrap().len())
        .sum();
    assert!(bytes < 500_000, "two disks take {bytes} bytes");
    let (key, _) = some_disk();
    let file = series_file(&dir, "disk", &key, 0);
    fs::write(&file, b"not a ring").unwrap();
    assert!(store.load_disk(&key).minute.is_empty());
    assert!(
        !file.exists()
            && dir
                .join(format!(
                    "{}.bad",
                    file.file_name().unwrap().to_string_lossy()
                ))
                .exists()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_second_instance_records_in_memory_only() {
    let dir = scratch("store-lock");
    let first = Store::open(dir.clone(), 100, &|_| true);
    assert!(!first.is_memory_only());
    let second = Store::open(dir.clone(), 200, &|pid| pid == 100);
    assert!(second.is_memory_only());
    let (key, tiered) = some_disk();
    second.save_disk(&key, &tiered).unwrap();
    assert!(
        !series_file(&dir, "disk", &key, 1).exists(),
        "nothing written"
    );
    assert!(second.load_disk(&key).hour.is_empty());
    second.release();
    assert!(
        dir.join(".lock").exists(),
        "a memory-only store leaves the lock alone"
    );
    first.release();
    assert!(!dir.join(".lock").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_lock_of_a_dead_process_is_taken_over() {
    let dir = scratch("store-stale");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".lock"), "4242").unwrap();
    let store = Store::open(dir.clone(), 7, &|pid| pid != 4242);
    assert!(!store.is_memory_only());
    assert_eq!(fs::read_to_string(dir.join(".lock")).unwrap(), "7");
    fs::write(dir.join(".lock"), "garbage").unwrap();
    assert!(!Store::open(dir.clone(), 8, &|_| true).is_memory_only());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_series_not_written_for_31_days_is_pruned_and_a_fresh_one_stays() {
    let dir = scratch("store-prune");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let (key, tiered) = some_disk();
    store.save_disk(&key, &tiered).unwrap();
    store.save_disk("old-disk", &tiered).unwrap();
    store.save_volume("C:\\", &Ring::new(VOLUME_CAP)).unwrap();
    for tier in [0, 1] {
        touch_old(&series_file(&dir, "disk", "old-disk", tier), 31);
    }
    touch_old(&series_file(&dir, "vol", "C:\\", 1), 31);
    store.prune(SystemTime::now());
    assert!(series_file(&dir, "disk", &key, 0).exists());
    assert!(!series_file(&dir, "disk", "old-disk", 0).exists());
    assert!(!series_file(&dir, "disk", "old-disk", 1).exists());
    assert!(!series_file(&dir, "vol", "C:\\", 1).exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_oldest_series_go_first_beyond_16_disks_and_32_volumes() {
    let dir = scratch("store-cap");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let (_, tiered) = some_disk();
    for n in 0..18 {
        let key = format!("disk-{n}");
        store.save_disk(&key, &tiered).unwrap();
        touch_old(&series_file(&dir, "disk", &key, 1), 20 - n);
        touch_old(&series_file(&dir, "disk", &key, 0), 20 - n);
    }
    for n in 0..34 {
        let key = format!("D{n}:\\");
        store.save_volume(&key, &Ring::new(VOLUME_CAP)).unwrap();
        touch_old(&series_file(&dir, "vol", &key, 1), 1 + (n % 20));
    }
    store.prune(SystemTime::now());
    let exists = |prefix: &str, key: &str, tier| series_file(&dir, prefix, key, tier).exists();
    assert!(
        !exists("disk", "disk-0", 1) && !exists("disk", "disk-1", 1),
        "the two oldest"
    );
    assert!(exists("disk", "disk-2", 1) && exists("disk", "disk-17", 0));
    let volumes = (0..34)
        .filter(|n| exists("vol", &format!("D{n}:\\"), 1))
        .count();
    assert_eq!(volumes, MAX_VOLUMES);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn volume_rings_round_trip() {
    let dir = scratch("store-vol");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let mut ring = Ring::new(VOLUME_CAP);
    ring.push(VolumePoint {
        at: 3600,
        used: 5,
        total: 9,
    });
    store.save_volume("C:\\", &ring).unwrap();
    assert_eq!(store.load_volume("C:\\"), ring);
    fs::remove_dir_all(dir).unwrap();
}
