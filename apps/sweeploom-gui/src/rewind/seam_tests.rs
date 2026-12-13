//! The display swap: pause, seek, resume and the races between them.

use std::time::SystemTime;

use eframe::egui;
use sweeploom_rewind::{FakeShape, FakeTimeline, Presence, Subject};

use super::*;
use crate::app::{SweepLoomApp, for_tests};

pub(super) fn small() -> FakeTimeline {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    FakeTimeline::demo(SystemTime::now(), shape)
}

/// An app whose live state is the newest frame of a made-up timeline.
pub(super) fn fake_app() -> (SweepLoomApp, FakeTimeline) {
    let mut app = for_tests();
    let fake = small();
    inject_fake(&mut app, &fake);
    (app, fake)
}

/// One UI frame of timeline work: pumps the inline worker, takes its answers.
pub(super) fn frame_of(app: &mut SweepLoomApp) {
    frame(app, &egui::Context::default());
}

/// Time of the frame the screens draw.
pub(super) fn shown(app: &SweepLoomApp) -> SystemTime {
    app.snapshot.as_ref().expect("snapshot").captured_at
}

/// Frames the worker holds.
pub(super) fn recorded(app: &SweepLoomApp) -> usize {
    let shared = app.rewind.handle.as_ref().expect("handle").shared();
    shared.lock().expect("shared").stats.frames
}

fn pids(app: &SweepLoomApp) -> Vec<u32> {
    let snapshot = app.snapshot.as_ref().expect("snapshot");
    snapshot.processes.iter().map(|p| p.pid).collect()
}

#[test]
fn pause_clones_the_live_state_once_and_keeps_the_screens_frozen() {
    let (mut app, fake) = fake_app();
    let before = app.snapshot.clone().expect("snapshot");
    let epoch = app.net.flows.epoch;
    pause(&mut app);
    assert!(app.rewind.is_rewound());
    let held = live(&app);
    let held_snapshot = held.snapshot.expect("stash");
    assert!(!std::ptr::eq(
        held_snapshot,
        app.snapshot.as_ref().expect("shown")
    ));
    assert!(held_snapshot.processes == before.processes);
    assert!(held.sessions == app.sessions.as_slice());
    assert_ne!(
        held.flows.epoch, app.net.flows.epoch,
        "the clone has its own epoch"
    );
    assert_eq!(app.net.flows.epoch, epoch, "the originals stay on screen");
    assert_eq!(shown(&app), fake.now);
    assert_eq!(shown_at(&app), Some(fake.now));
}

#[test]
fn seeking_shows_the_past_once_the_moment_arrives_and_resume_restores_live_exactly() {
    let (mut app, fake) = fake_app();
    let live_before = app.snapshot.clone().expect("snapshot");
    let sessions_before = app.sessions.clone();
    seek(&mut app, fake.ago(130));
    assert_eq!(
        shown(&app),
        fake.now,
        "the old moment stays until the answer arrives"
    );
    assert_eq!(cursor(&app), Some(fake.ago(130)));
    frame_of(&mut app);
    assert_eq!(shown(&app), fake.ago(130));
    assert!(pids(&app).contains(&9400), "powershell ran at -2:10");
    assert!(!pids(&app).contains(&9600), "uvicorn was not running yet");
    let running_now = live(&app).snapshot.expect("live");
    assert!(running_now.processes.iter().any(|p| p.pid == 9600));
    assert!(tail(&app).is_some_and(|t| t.cpu.len() == 60));
    let first = app.snapshot.as_ref().expect("shown").processes[0].key;
    assert!(proc_tail(&app, first).is_some());
    resume(&mut app);
    assert!(!app.rewind.is_rewound() && app.rewind.stash.is_none());
    let now = app.snapshot.as_ref().expect("live again");
    assert!(now.processes == live_before.processes && now.captured_at == live_before.captured_at);
    assert!(app.sessions == sessions_before);
    assert_eq!(shown_at(&app), None);
}

#[test]
fn a_late_moment_of_an_older_request_never_replaces_a_newer_pause() {
    let (mut app, fake) = fake_app();
    seek(&mut app, fake.ago(100));
    // The worker answers only when a frame pumps it, so this answer is late.
    resume(&mut app);
    pause(&mut app);
    frame_of(&mut app);
    assert_eq!(shown(&app), fake.now, "the pause frame stays");
    assert!(
        app.rewind.shown.tail.is_none(),
        "the stale moment was trashed unseen"
    );
    seek(&mut app, fake.ago(50));
    frame_of(&mut app);
    assert_eq!(shown(&app), fake.ago(50));
}

#[test]
fn a_resume_requested_inside_with_live_is_applied_on_exit() {
    let (mut app, fake) = fake_app();
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    let seen_inside = app.with_live(|app| {
        resume(app);
        assert!(app.rewind.is_rewound(), "the mode changes only on exit");
        shown(app)
    });
    assert_eq!(seen_inside, fake.now, "inside, the fields hold live state");
    assert!(!app.rewind.is_rewound());
    assert_eq!(shown(&app), fake.now);
    app.with_live(|app| {
        pause(app);
        assert!(!app.rewind.is_rewound());
    });
    assert!(
        app.rewind.is_rewound(),
        "a pause asked for while live waits the same way"
    );
}

#[test]
fn with_live_swaps_and_swaps_back_and_nested_calls_just_run() {
    let (mut app, fake) = fake_app();
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    let inside = app.with_live(|app| {
        let nested = app.with_live(|app| shown(app));
        (shown(app), nested)
    });
    assert_eq!(inside, (fake.now, fake.now));
    assert_eq!(shown(&app), fake.ago(130), "the shown moment is back");
}

#[test]
fn guard_present_resumes_and_refuses_while_rewound() {
    let (mut app, fake) = fake_app();
    assert!(guard_present(&mut app), "live passes");
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    assert!(
        app.with_live(guard_present),
        "inside with_live the fields are live"
    );
    assert!(app.rewind.is_rewound());
    assert!(!guard_present(&mut app));
    assert!(!app.rewind.is_rewound());
    let said = app.action_message.clone().unwrap_or_default();
    assert_eq!(said, "Back to live. Check the process and confirm again.");
    assert!(guard_present(&mut app));
}

#[test]
fn stepping_goes_one_frame_at_a_time_and_right_never_resumes() {
    let (mut app, fake) = fake_app();
    step(&mut app, 1);
    assert!(!app.rewind.is_rewound(), "right from live does nothing");
    for (dir, want) in [(-1, 1), (-1, 2), (1, 1)] {
        step(&mut app, dir);
        frame_of(&mut app);
        assert_eq!(shown(&app), fake.ago(want));
    }
    step_secs(&mut app, -10);
    frame_of(&mut app);
    assert_eq!(shown(&app), fake.ago(11));
    step_secs(&mut app, 100);
    frame_of(&mut app);
    assert_eq!(shown(&app), fake.now, "forward stops at the newest frame");
    assert!(app.rewind.is_rewound());
}

#[test]
fn presence_and_the_view_helpers_follow_the_shown_moment() {
    let (mut app, fake) = fake_app();
    assert!(alert_visible(&app, fake.ago(5)) && copy_suffix(&app).is_none());
    assert!(chart_mark(&app).is_none() && pill(&app).is_none());
    assert!(view_now(&app) >= fake.now);
    seek(&mut app, fake.ago(200));
    frame_of(&mut app);
    assert!(alert_visible(&app, fake.ago(300)) && !alert_visible(&app, fake.ago(100)));
    assert_eq!(chart_mark(&app).map(|m| m.0), Some(fake.ago(200)));
    assert_eq!(view_now(&app), fake.ago(200));
    assert!(copy_suffix(&app).is_some_and(|s| s.ends_with("(SweepLoom timeline)")));
    let shown_processes = &app.snapshot.as_ref().expect("shown").processes;
    let vite = shown_processes
        .iter()
        .find(|p| p.pid == 9200)
        .expect("vite")
        .key;
    let subject = Subject::Process(vite);
    assert_eq!(presence(&app, &subject), Presence::Present);
    seek(&mut app, fake.ago(400));
    frame_of(&mut app);
    assert!(matches!(presence(&app, &subject), Presence::NotYet { .. }));
    let text = pill(&app).expect("pill");
    assert!(text.age.starts_with("6 m"), "{}", text.age);
    assert!(!out_of_window(&app));
    let cores = core_history(&app, &egui::Context::default());
    assert_eq!(cores.cores.len(), 16);
    assert!(
        host_at(&app).gpu_pct.is_some(),
        "the fake timeline carries host meters"
    );
}

#[test]
fn a_clear_resumes_and_empties_the_timeline() {
    let (mut app, fake) = fake_app();
    seek(&mut app, fake.ago(130));
    frame_of(&mut app);
    clear(&mut app, sweeploom_rewind::ClearReason::User);
    assert!(!app.rewind.is_rewound());
    assert_eq!(shown(&app), fake.now);
    frame_of(&mut app);
    let shared = app.rewind.handle.as_ref().expect("handle").shared();
    let shared = shared.lock().expect("shared");
    assert_eq!((shared.stats.frames, shared.oldest), (0, None));
    assert!(shared.spark.is_empty());
}
