//! F.1 `cadence`: which sample is taken, the light path and the background gate.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use sweeploom_process::ProcessSnapshotSet;

use super::*;
use crate::nav::Nav;
use crate::prefs::PowerMode;

const S: fn(u64) -> Duration = Duration::from_secs;

fn prefs(power: PowerMode, live: bool, background: bool) -> Prefs {
    Prefs {
        power,
        watch_live: live,
        watch_background: background,
        ..Prefs::default()
    }
}

#[test]
fn live_screens_take_the_full_sample_and_others_a_light_one() {
    let balanced = prefs(PowerMode::Balanced, true, false);
    let full = Nav::Overview.needs_live_sample();
    let plan = |p: &Prefs, full, wants, since: u64, light: Option<u64>| {
        sample_plan(p, full, wants, S(since), light.map(S))
    };
    assert_eq!(
        plan(&balanced, full, true, 60, None),
        Some(SampleKind::Full)
    );
    let cleanup = Nav::Cleanup.needs_live_sample();
    assert!(!cleanup);
    assert_eq!(
        plan(&balanced, cleanup, true, 60, None),
        Some(SampleKind::WatchOnly)
    );
    assert_eq!(plan(&balanced, cleanup, true, 60, Some(4)), None);
    assert_eq!(
        plan(&balanced, cleanup, true, 60, Some(5)),
        Some(SampleKind::WatchOnly)
    );
    // Watch off: nothing on screens that do not sample.
    assert_eq!(plan(&balanced, cleanup, false, 60, None), None);
    // Low power: 8 s between light samples.
    let low = prefs(PowerMode::Low, true, false);
    assert_eq!(plan(&low, cleanup, true, 60, Some(7)), None);
    assert_eq!(
        plan(&low, cleanup, true, 60, Some(8)),
        Some(SampleKind::WatchOnly)
    );
    // A full sample a moment ago also counts as fresh data.
    assert_eq!(plan(&balanced, cleanup, true, 2, None), None);
}

#[test]
fn background_samples_come_every_thirty_seconds_only_when_allowed() {
    let now = Instant::now();
    let on = prefs(PowerMode::Balanced, true, true);
    assert!(background_due(&on, None, now));
    assert!(!background_due(&on, now.checked_sub(S(10)), now));
    assert!(background_due(&on, now.checked_sub(S(30)), now));
    assert!(!background_due(
        &prefs(PowerMode::Balanced, true, false),
        None,
        now
    ));
    assert!(!background_due(
        &prefs(PowerMode::Balanced, false, true),
        None,
        now
    ));
    assert_eq!(cadence(&on, SampleKind::Background), S(30));
    assert_eq!(cadence(&on, SampleKind::WatchOnly), S(5));
}

fn live_app() -> SweepLoomApp {
    let mut app = crate::app::for_tests();
    app.watch = Watch::live_for_tests();
    app
}

#[test]
fn a_light_sample_leaves_history_and_sessions_alone() {
    let mut app = live_app();
    let history = app.history.len();
    let sessions = app.sessions.len();
    let last_sample = app.last_sample;
    let snapshot = ProcessSnapshotSet {
        captured_at: SystemTime::now(),
        processes: Vec::new(),
        memory: Default::default(),
        cpu: Default::default(),
        total_rss_bytes: 0,
    };
    light(&mut app, snapshot, SampleKind::WatchOnly);
    assert_eq!(app.history.len(), history);
    assert_eq!(app.sessions.len(), sessions);
    assert_eq!(app.last_sample, last_sample);
    assert!(app.watch.last_light().is_some());
}

#[test]
fn hidden_without_the_background_setting_takes_no_sample() {
    let ctx = egui::Context::default();
    let mut app = live_app();
    app.prefs.watch_background = false;
    assert_eq!(app.watch_in_background(&ctx), S(60));
    assert!(app.live_rx.is_none());
    let mut inert = crate::app::for_tests();
    inert.prefs.watch_background = true;
    assert_eq!(inert.watch_in_background(&ctx), S(60));
    assert!(inert.live_rx.is_none());
}

#[test]
fn tray_text_counts_new_alerts() {
    assert_eq!(tray_text(0), "SweepLoom");
    assert_eq!(tray_text(1), "SweepLoom: 1 new Watch alert");
    assert_eq!(tray_text(3), "SweepLoom: 3 new Watch alerts");
}
