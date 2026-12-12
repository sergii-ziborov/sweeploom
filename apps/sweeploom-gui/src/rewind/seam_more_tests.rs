//! More seam tests: stalls, the page closure and switching the timeline off.

use std::time::{Duration, SystemTime};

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
