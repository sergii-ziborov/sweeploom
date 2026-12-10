use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;
use crate::app::for_tests;
use crate::volumes_live::VolumesLive;

fn volume(free: u64) -> Vec<(PathBuf, u64, u64)> {
    vec![(PathBuf::from("/data"), 1_000, free)]
}

fn counting_app() -> (SweepLoomApp, Arc<AtomicUsize>) {
    let mut app = for_tests();
    app.volumes = volume(900);
    let reads = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&reads);
    app.volumes_live = VolumesLive::with_reader(Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        volume(500)
    }));
    (app, reads)
}

#[test]
fn a_visible_window_refreshes_the_volumes_through_the_gate_and_the_app_keeps_the_new_values() {
    let (mut app, reads) = counting_app();
    let ctx = egui::Context::default();
    for _ in 0..400 {
        tick(&mut app, &ctx);
        if app.volumes == volume(500) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        app.volumes,
        volume(500),
        "the Disk card sees the new free space"
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_hidden_window_reads_nothing_and_showing_it_forces_a_read() {
    let (mut app, reads) = counting_app();
    app.gate.set_hidden(true);
    let ctx = egui::Context::default();
    for _ in 0..5 {
        tick(&mut app, &ctx);
    }
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(
        reads.load(Ordering::SeqCst),
        0,
        "tray deep idle reads no volumes"
    );
    app.gate.set_hidden(false);
    app.volumes_live.force();
    for _ in 0..400 {
        tick(&mut app, &ctx);
        if reads.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn what_is_on_screen_sets_the_levels_and_exit_stops_the_gate() {
    let mut app = for_tests();
    let ctx = egui::Context::default();
    app.nav = Nav::Overview;
    tick(&mut app, &ctx);
    assert_eq!(
        app.gate.interval(Who::Host),
        Some(Duration::from_secs(3)),
        "Overview is Visible at Balanced"
    );
    assert_eq!(app.gate.interval(Who::Disks), Some(Duration::from_secs(60)));
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Activity;
    tick(&mut app, &ctx);
    assert_eq!(
        app.gate.interval(Who::Disks),
        Some(Duration::from_secs(1)),
        "Activity is Live"
    );
    app.prefs.power = crate::prefs::PowerMode::Low;
    app.prefs.metrics_background = false;
    app.gate.set_hidden(true);
    tick(&mut app, &ctx);
    assert_eq!(
        app.gate.interval(Who::Host),
        None,
        "hidden with history off pauses"
    );
    assert!(!app.gate.stopping());
    on_exit(&mut app);
    assert!(app.gate.stopping());
}
