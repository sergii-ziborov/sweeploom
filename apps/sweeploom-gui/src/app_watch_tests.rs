//! F.1 `cadence`: which sample is taken, the light path and the background gate.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use sweeploom_process::ProcessSnapshotSet;

use super::*;
use crate::nav::Nav;
use crate::prefs::PowerMode;
use crate::prefs_rewind::TrayMode;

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
    app.prefs.rewind.tray = TrayMode::Clear;
    assert_eq!(app.watch_in_background(&ctx), S(60));
    assert!(app.live_rx.is_none());
    let mut inert = crate::app::for_tests();
    inert.prefs.watch_background = true;
    inert.prefs.rewind.tray = TrayMode::Clear;
    assert_eq!(inert.watch_in_background(&ctx), S(60));
    assert!(inert.live_rx.is_none());
}

fn tray_prefs(tray: TrayMode, enabled: bool, live: bool, background: bool) -> Prefs {
    let mut prefs = prefs(PowerMode::Balanced, live, background);
    prefs.rewind.tray = tray;
    prefs.rewind.enabled = enabled;
    prefs
}

#[test]
fn keep_samples_the_tray_every_thirty_seconds_with_watch_in_background_off() {
    let now = Instant::now();
    let due = |p: &Prefs, ago: Option<u64>| {
        tray_due(p, false, ago.and_then(|s| now.checked_sub(S(s))), now)
    };
    let keep = tray_prefs(TrayMode::Keep, true, true, false);
    assert!(due(&keep, None), "the first one is due at once");
    assert!(!due(&keep, Some(10)));
    assert!(!due(&keep, Some(29)));
    assert!(due(&keep, Some(30)));
    // Watch off entirely: still sampled for the timeline.
    assert!(due(&tray_prefs(TrayMode::Keep, true, false, false), None));
    assert_eq!(tray_wait(now.checked_sub(S(10)), now), S(20));
    assert_eq!(tray_wait(None, now), Duration::ZERO);
}

#[test]
fn without_keep_or_without_the_timeline_the_tray_is_not_sampled() {
    let now = Instant::now();
    for p in [
        tray_prefs(TrayMode::Clear, true, true, false),
        tray_prefs(TrayMode::Clear, true, false, false),
        tray_prefs(TrayMode::Keep, false, true, false),
    ] {
        assert!(!tray_due(&p, false, None, now));
    }
}

#[test]
fn with_watch_in_the_background_the_watch_path_rules_and_nothing_changes() {
    let now = Instant::now();
    let keep = tray_prefs(TrayMode::Keep, true, true, true);
    assert!(watch_runs_in_tray(&keep, false));
    assert!(!tray_due(&keep, false, None, now), "no second sampler");
    assert!(background_due(&keep, None, now));
    // An inert Watch does not run, so the timeline samples on its own.
    assert!(!watch_runs_in_tray(&keep, true));
    assert!(tray_due(&keep, true, None, now));
}

#[test]
fn hidden_with_keep_spawns_a_background_sample_and_wakes_within_thirty_seconds() {
    let ctx = egui::Context::default();
    let mut app = live_app();
    app.prefs.watch_background = false;
    app.prefs.rewind.tray = TrayMode::Keep;
    app.prefs.rewind.enabled = true;
    let light_before = app.watch.last_light();
    // The worker has not started (an autostart to the tray, or a lock): a
    // sample would be thrown away, so none is taken.
    assert_eq!(app.watch_in_background(&ctx), S(60));
    assert!(app.live_rx.is_none());
    assert!(app.last_tray_sample.is_none());
    // With a running worker, the sample is taken.
    let rewind_prefs = app.prefs.rewind.clone();
    app.rewind = crate::rewind::Rewind::new(&rewind_prefs);
    let _ = app.rewind.tap(&rewind_prefs, true);
    assert!(app.rewind.can_record());
    assert!(app.watch_in_background(&ctx) <= S(30));
    assert!(app.live_rx.is_some(), "a sample is running");
    assert!(app.last_tray_sample.is_some());
    assert_eq!(
        app.watch.last_light(),
        light_before,
        "Watch timers untouched"
    );
    // The next call, a moment later, takes no second sample.
    let first = app.last_tray_sample;
    assert!(app.watch_in_background(&ctx) <= S(30));
    assert_eq!(app.last_tray_sample, first);
    app.rewind.stop();
}

#[test]
fn tray_text_counts_new_alerts() {
    assert_eq!(tray_text(0), "SweepLoom");
    assert_eq!(tray_text(1), "SweepLoom: 1 new Watch alert");
    assert_eq!(tray_text(3), "SweepLoom: 3 new Watch alerts");
}
