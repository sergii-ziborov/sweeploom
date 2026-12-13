//! Stopping is a present-tense action: a rewound click goes back to live,
//! looks the subject up in the live state and only then confirms.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::{LiveSession, ProcessKey};
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::*;
use crate::app::{SweepLoomApp, for_tests};

fn fake_app() -> (SweepLoomApp, FakeTimeline) {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    let fake = FakeTimeline::demo(SystemTime::now(), shape);
    let mut app = for_tests();
    crate::rewind::inject_fake(&mut app, &fake);
    (app, fake)
}

fn seek_to(app: &mut SweepLoomApp, fake: &FakeTimeline, secs: u64) {
    crate::rewind::seek(app, fake.ago(secs));
    crate::rewind::frame(app, &egui::Context::default());
}

fn session_with(app: &SweepLoomApp, pid: u32) -> LiveSession {
    let found = app
        .sessions
        .iter()
        .find(|s| s.processes.iter().any(|k| k.pid == pid));
    found.expect("session").clone()
}

#[test]
fn terminate_on_a_session_that_is_gone_says_so_and_opens_nothing() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let vite = session_with(&app, 9200);
    terminate_click(&mut app, &vite);
    assert!(!app.rewind.is_rewound(), "it went back to live first");
    assert!(app.pending_stop.is_none() && !app.confirm_terminate);
    let said = app.action_message.clone().unwrap_or_default();
    assert!(
        said.starts_with("node.exe (pid 9200) is not running now"),
        "{said}"
    );
    assert!(said.contains("(exited "), "{said}");
}

#[test]
fn terminate_on_a_present_session_freezes_the_live_membership() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let claude = session_with(&app, 9500);
    // The live session has grown a member since the shown moment.
    let extra = ProcessKey::new(7777, Some(SystemTime::now() - Duration::from_secs(5)));
    let id = claude.id;
    let held = live_stash_mut(&mut app);
    let live = held
        .sessions
        .iter_mut()
        .find(|s| s.id == id)
        .expect("live session");
    live.processes.push(extra);
    terminate_click(&mut app, &claude);
    assert!(!app.rewind.is_rewound());
    let pending = app.pending_stop.clone().expect("the confirmation opens");
    assert!(app.confirm_terminate);
    assert!(
        pending.approved_keys.contains(&extra),
        "the live membership was frozen"
    );
    assert_eq!(pending.approved_keys.len(), claude.processes.len() + 1);
}

fn run_draw(app: &mut SweepLoomApp, session: &LiveSession, events: Vec<egui::Event>) {
    let ctx = egui::Context::default();
    let frame = |app: &mut SweepLoomApp, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            events,
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(app, ui, session));
        });
    };
    frame(app, Vec::new());
    frame(app, events);
}

#[test]
fn a_terminate_click_while_rewound_keeps_its_own_confirmation() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let claude = session_with(&app, 9500);
    // The membership now differs from the shown moment, the usual reason to rewind.
    let extra = ProcessKey::new(7777, Some(SystemTime::now() - Duration::from_secs(5)));
    let id = claude.id;
    let held = live_stash_mut(&mut app);
    let live = held.sessions.iter_mut().find(|s| s.id == id).expect("live");
    live.processes.push(extra);
    let at = egui::pos2(24.0, 24.0);
    let button = egui::PointerButton::Primary;
    let click = |pressed| egui::Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let events = vec![egui::Event::PointerMoved(at), click(true), click(false)];
    run_draw(&mut app, &claude, events);
    assert!(!app.rewind.is_rewound(), "the click went back to live");
    assert!(app.confirm_terminate, "{:?}", app.action_message);
    let pending = app.pending_stop.clone().expect("frozen from the live set");
    assert!(pending.approved_keys.contains(&extra));
}

fn live_stash_mut(app: &mut SweepLoomApp) -> &mut crate::rewind::Stash {
    app.rewind_stash_for_tests().expect("rewound")
}

#[test]
fn a_stop_never_runs_while_rewound() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let dead = ProcessKey::new(1, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)));
    apply_stop(&mut app, &[dead], false);
    assert!(!app.rewind.is_rewound(), "the guard went back to live");
    assert!(app.pending_force.is_none(), "and refused");
    let said = app.action_message.clone().unwrap_or_default();
    assert_eq!(said, "Back to live. Check the process and confirm again.");
}

#[test]
fn planned_termination_never_runs_while_rewound() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let shown = session_with(&app, 9200);
    app.planned_keys.extend(shown.processes.iter().copied());
    app.confirm_planned = true;
    app.terminate_planned();
    assert!(!app.rewind.is_rewound(), "the guard went back to live");
    assert!(app.pending_force.is_none(), "and refused");
    let said = app.action_message.clone().unwrap_or_default();
    assert_eq!(said, "Back to live. Check the process and confirm again.");
}

fn run_force(app: &mut SweepLoomApp) -> bool {
    let ctx = egui::Context::default();
    let mut shown = false;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| shown = draw_force(app, ui));
    });
    shown
}

#[test]
fn the_force_panel_follows_the_live_set_after_a_pause_and_after_a_resume() {
    let (mut app, fake) = fake_app();
    let running_now = app
        .snapshot
        .as_ref()
        .expect("live")
        .processes
        .iter()
        .find(|p| p.pid == 9600)
        .expect("uvicorn")
        .key;
    app.pending_force = Some(vec![running_now]);
    seek_to(&mut app, &fake, 200);
    assert!(
        run_force(&mut app),
        "running now, though the moment shown lacks it"
    );
    assert!(app.pending_force.is_some());
    crate::rewind::resume(&mut app);
    assert!(run_force(&mut app));

    // A process that ended is not offered a force kill because the past shows it.
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let gone = app
        .snapshot
        .as_ref()
        .expect("shown")
        .processes
        .iter()
        .find(|p| p.pid == 9200)
        .expect("vite")
        .key;
    app.pending_force = Some(vec![gone]);
    assert!(!run_force(&mut app), "vite is not running now");
    assert!(app.pending_force.is_none());
}

#[test]
fn the_git_check_answers_from_the_cache_only_while_held() {
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join("sweeploom-rewind-git-held");
    assert_eq!(
        super::super::session_git::blocked_with(&ctx, &dir, true),
        None
    );
    assert!(
        !super::super::session_git::tracked(&dir),
        "no inspect was started"
    );
}
