//! More seam tests: stalls, the page closure and switching the timeline off.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;

use super::seam_tests::{fake_app, frame_of, recorded, shown};
use super::*;
use crate::app::for_tests;

#[test]
fn a_ui_stall_clears_the_timeline_and_a_short_gap_does_not() {
    let (mut stalled, _) = fake_app();
    let before = recorded(&stalled);
    assert!(before > 100);
    stalled
        .rewind
        .beat
        .beat(SystemTime::now() - Duration::from_secs(300));
    frame_of(&mut stalled);
    assert_eq!(recorded(&stalled), 0);

    let (mut fine, _) = fake_app();
    fine.rewind
        .beat
        .beat(SystemTime::now() - Duration::from_secs(100));
    frame_of(&mut fine);
    assert_eq!(recorded(&fine), before);
}

#[test]
fn the_cores_card_stops_with_a_pause_at_now() {
    use crate::widgets::cpu_cores;
    let (mut app, _) = fake_app();
    let ctx = egui::Context::default();
    let mut sample = app.snapshot.clone().expect("live");
    cpu_cores::record(&ctx, &sample);
    pause(&mut app);
    frame(&mut app, &ctx);
    // The live history keeps growing while paused; the card must not.
    sample.captured_at += Duration::from_secs(1);
    cpu_cores::record(&ctx, &sample);
    assert_eq!(cpu_cores::history(&ctx).total.len(), 2);
    assert_eq!(core_history(&app, &ctx).total.len(), 1);
}

#[test]
fn a_seek_on_an_empty_timeline_stops_polling() {
    let (mut app, fake) = fake_app();
    clear(&mut app, sweeploom_rewind::ClearReason::User);
    frame_of(&mut app);
    seek(&mut app, fake.ago(10));
    assert!(app.rewind.waiting.is_some(), "the request is in flight");
    frame_of(&mut app);
    assert!(
        app.rewind.waiting.is_none(),
        "nothing to show, so no answer is coming and no 60 fps repaint"
    );
    assert!(app.rewind.is_rewound(), "still paused, on the live frame");
}

#[test]
fn the_page_closure_of_a_non_timeline_screen_sees_live_state() {
    let (mut app, fake) = fake_app();
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    let ctx = egui::Context::default();
    let mut seen = Vec::new();
    for nav in [crate::nav::Nav::Cleanup, crate::nav::Nav::Overview] {
        app.nav = nav;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::chrome::page_with(&mut app, ui, |app, _| seen.push((nav, shown(app))));
            });
        });
    }
    assert_eq!(
        seen[0],
        (crate::nav::Nav::Cleanup, fake.now),
        "Cleanup draws live"
    );
    assert_eq!(
        seen[1],
        (crate::nav::Nav::Overview, fake.ago(130)),
        "Overview draws the moment"
    );
}

#[test]
fn turning_the_timeline_off_clears_and_stops_the_worker_and_on_starts_it_again() {
    let mut app = for_tests();
    let prefs = app.prefs.rewind.clone();
    app.rewind = Rewind::new(&prefs);
    assert!(app.rewind.tap(&prefs, true).tap.is_on());
    app.prefs.rewind.enabled = false;
    frame_of(&mut app);
    assert!(app.rewind.handle.is_none(), "Off stops the worker");
    let off = app.prefs.rewind.clone();
    assert!(!app.rewind.tap(&off, true).tap.is_on());
    app.prefs.rewind.enabled = true;
    frame_of(&mut app);
    let on = app.prefs.rewind.clone();
    assert!(app.rewind.tap(&on, true).tap.is_on(), "On starts it again");
    app.rewind.stop();
}

/// One frame of timeline work in a window that is (not) minimized.
fn frame_minimized(app: &mut crate::app::SweepLoomApp, minimized: bool) {
    let mut raw = egui::RawInput::default();
    raw.viewports.insert(
        egui::ViewportId::ROOT,
        egui::ViewportInfo {
            minimized: Some(minimized),
            ..Default::default()
        },
    );
    let _ = egui::Context::default().run(raw, |ctx| frame(app, ctx));
}

#[test]
fn a_minimized_window_is_never_a_stall_but_a_visible_one_still_is() {
    let (mut away, _) = fake_app();
    let before = recorded(&away);
    // The last frame was ten minutes ago, then the window was minimized.
    let long = Duration::from_secs(600);
    away.rewind.beat.beat_at(
        SystemTime::now() - long,
        Instant::now().checked_sub(long).expect("uptime"),
        false,
    );
    frame_minimized(&mut away, true);
    frame_minimized(&mut away, false);
    assert_eq!(recorded(&away), before, "minimize and restore wipe nothing");

    // The same ten minutes, but the monotonic clock saw only two seconds of
    // them: the machine slept while the window was minimized.
    let (mut slept, _) = fake_app();
    slept.rewind.beat.beat_at(
        SystemTime::now() - long,
        Instant::now() - Duration::from_secs(2),
        false,
    );
    frame_minimized(&mut slept, true);
    assert_eq!(recorded(&slept), 0, "a sleep while minimized still clears");

    let (mut up, _) = fake_app();
    up.rewind
        .beat
        .beat(SystemTime::now() - Duration::from_secs(600));
    frame_minimized(&mut up, false);
    assert_eq!(recorded(&up), 0, "a long silence while up is a sleep");
}
