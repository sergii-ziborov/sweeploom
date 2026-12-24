//! Worker lifecycle tests use tiny in-memory reports, never OS inventory.

use std::time::Duration;

use super::*;

fn wait(cache: &mut InventoryCache<u32>) {
    for _ in 0..200 {
        cache.take_finished();
        if cache.latest().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("inventory worker did not finish");
}

#[test]
fn inventory_cache_starts_one_worker_and_keeps_refresh_stable() {
    let ctx = egui::Context::default();
    let mut cache = InventoryCache::default();
    cache.want(&ctx, Duration::from_secs(30), || 7);
    assert!(cache.pending());
    cache.want(&ctx, Duration::from_secs(30), || 9);
    wait(&mut cache);
    assert_eq!(cache.latest(), Some(&7));

    cache.refresh();
    assert_eq!(cache.latest(), Some(&7));
    cache.want(&ctx, Duration::from_secs(30), || 11);
    assert_eq!(cache.latest(), Some(&7));
    for _ in 0..200 {
        cache.take_finished();
        if cache.latest() == Some(&11) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(cache.latest(), Some(&11));
    assert!(!cache.pending());
}

#[test]
fn inventory_cache_clears_a_disconnected_worker() {
    let (tx, rx) = crossbeam_channel::bounded::<u32>(1);
    drop(tx);
    let mut cache = InventoryCache {
        stored: None,
        pending: Some(rx),
        dirty: false,
    };
    cache.take_finished();
    assert!(!cache.pending());
    assert!(cache.latest().is_none());
}
