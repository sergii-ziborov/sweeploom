//! Recording while in the tray (4.9 of the rewind spec).

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_rewind::{EventKind, RecordKind};

use super::seam_tests::{fake_app, frame_of, recorded, shown};
use super::*;
use crate::app::SweepLoomApp;
use crate::prefs_rewind::TrayMode;

fn events(app: &SweepLoomApp) -> Vec<EventKind> {
    let shared = app.rewind.handle.as_ref().expect("handle").shared();
    let shared = shared.lock().expect("shared");
    let all = shared.events.iter().flat_map(|chunk| chunk.iter());
    all.map(|event| event.kind).collect()
}

#[test]
fn hiding_with_keep_resumes_but_keeps_the_frames_and_records_tray_samples() {
    let (mut app, fake) = fake_app();
    assert_eq!(
        app.prefs.rewind.tray,
        if cfg!(windows) {
            TrayMode::Keep
        } else {
            TrayMode::Clear
        }
    );
    app.prefs.rewind.tray = TrayMode::Keep;
    let before = recorded(&app);
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    let ctx = egui::Context::default();
    app.enter_background(&ctx);
    assert!(
        !app.rewind.is_rewound(),
        "a paused timeline returns to live on hide"
    );
    frame_of(&mut app);
    assert_eq!(recorded(&app), before, "nothing was cleared");
    // The tray's Watch sample is offered as a light, hidden frame.
    let tap = app.rewind.handle.as_ref().expect("handle").tap();
    let mut sample = fake.samples.last().expect("sample").snapshot.clone();
    sample.captured_at += Duration::from_secs(30);
    assert!(tap.offer_with(&sample, RecordKind::Light, true));
    frame_of(&mut app);
    assert_eq!(recorded(&app), before + 1);
    app.leave_background(&ctx);
    frame_of(&mut app);
    let tray = events(&app)
        .into_iter()
        .filter(|k| *k == EventKind::Tray)
        .count();
    assert_eq!(tray, 2, "hidden and shown are both marked");
}

#[test]
fn leaving_the_background_of_a_window_that_never_hid_marks_nothing() {
    let (mut app, _) = fake_app();
    app.prefs.rewind.tray = TrayMode::Keep;
    assert!(!app.hidden);
    // Settings does this when the tray checkbox is turned off.
    app.leave_background(&egui::Context::default());
    frame_of(&mut app);
    assert!(!events(&app).contains(&EventKind::Tray));
}

#[test]
fn hiding_with_clear_resumes_and_clears() {
    let (mut app, fake) = fake_app();
    app.prefs.rewind.tray = TrayMode::Clear;
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    app.enter_background(&egui::Context::default());
    assert!(!app.rewind.is_rewound());
    frame_of(&mut app);
    assert_eq!(recorded(&app), 0);
    assert!(events(&app).contains(&EventKind::Cleared));
}

#[test]
fn a_hide_longer_than_the_stall_limit_is_not_a_sleep() {
    let (mut app, _) = fake_app();
    app.prefs.rewind.tray = TrayMode::Keep;
    let before = recorded(&app);
    // The last visible frame was five minutes ago, then the window hid.
    app.rewind
        .beat
        .beat(SystemTime::now() - Duration::from_secs(300));
    let ctx = egui::Context::default();
    app.enter_background(&ctx);
    app.leave_background(&ctx);
    frame_of(&mut app);
    assert_eq!(
        recorded(&app),
        before,
        "the stall clock restarted on hide and on show"
    );
}

#[test]
fn locking_clears_in_both_tray_modes() {
    for mode in [TrayMode::Keep, TrayMode::Clear] {
        let (mut app, fake) = fake_app();
        app.prefs.rewind.tray = mode;
        seek(&mut app, fake.ago(130));
        frame_of(&mut app);
        on_power(&mut app, Power::Locked);
        assert!(!app.rewind.is_rewound());
        assert_eq!(shown(&app), fake.now);
        frame_of(&mut app);
        assert_eq!(recorded(&app), 0, "{mode:?}");
        on_power(&mut app, Power::Suspend);
        on_power(&mut app, Power::Resume);
        assert!(
            app.rewind.power.blocked(),
            "resume must not override a session lock"
        );
        on_power(&mut app, Power::Unlocked);
        assert!(!app.rewind.power.blocked());
        let (mut slept, _) = fake_app();
        slept.prefs.rewind.tray = mode;
        on_power(&mut slept, Power::Suspend);
        frame_of(&mut slept);
        assert_eq!(recorded(&slept), 0, "{mode:?}");
    }
}
