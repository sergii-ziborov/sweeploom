//! The Inspector while the timeline shows a past moment: it follows the moment,
//! never writes ghost bookkeeping from it, keeps its jobs on live state, and
//! stopping acts on now.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::disk_job::DiskJob;
use super::io_track::IoTrack;
use super::scope::{self, State};
use super::tests::frame;
use super::*;
use crate::app::SweepLoomApp;

fn fake_app() -> (SweepLoomApp, FakeTimeline) {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    let fake = FakeTimeline::demo(SystemTime::now(), shape);
    let mut app = crate::app::for_tests();
    crate::rewind::inject_fake(&mut app, &fake);
    app.inspect.disk = DiskJob::with_runner(Arc::new(|_, _, _| {}), true);
    app.inspect.io = IoTrack::with_runner(Arc::new(|_| Vec::new()), true);
    (app, fake)
}

fn seek_to(app: &mut SweepLoomApp, fake: &FakeTimeline, secs: u64) {
    crate::rewind::seek(app, fake.ago(secs));
    crate::rewind::frame(app, &egui::Context::default());
}

fn key_in(snapshot: Option<&sweeploom_process::ProcessSnapshotSet>, pid: u32) -> ProcessKey {
    let found = snapshot.and_then(|s| s.processes.iter().find(|p| p.pid == pid));
    found.expect("process in the snapshot").key
}

fn run_frames(app: &mut SweepLoomApp, count: usize) {
    let ctx = egui::Context::default();
    for _ in 0..count {
        let _ = frame(&ctx, app, Vec::new());
    }
}

/// Vite ran from -5:05 to -1:00; uvicorn started 20 s ago.
const VITE: u32 = 9200;
const UVICORN: u32 = 9600;

#[test]
fn opening_on_a_subject_absent_at_t_then_resuming_leaves_no_ghost_and_no_gone_since() {
    let (mut app, fake) = fake_app();
    let key = key_in(crate::rewind::live(&app).snapshot, UVICORN);
    seek_to(&mut app, &fake, 200);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    run_frames(&mut app, 3);
    let open = app.inspect.open.as_ref().expect("open");
    assert_eq!(scope::state(open, &app), State::Absent);
    assert!(open.gone_since.is_none() && open.ghost.is_none() && open.last.is_none());
    crate::rewind::resume(&mut app);
    run_frames(&mut app, 3);
    let open = app.inspect.open.as_ref().expect("open");
    assert_eq!(scope::state(open, &app), State::Running);
    assert!(open.gone_since.is_none() && open.ghost.is_none());
}

#[test]
fn a_subject_shown_at_t_that_ended_since_leaves_no_ghost_after_resuming() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), VITE);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    run_frames(&mut app, 2);
    let open = app.inspect.open.as_ref().expect("open");
    assert_eq!(
        scope::state(open, &app),
        State::Running,
        "vite ran at -3:20"
    );
    assert!(open.last.is_none(), "nothing is frozen from a past moment");
    crate::rewind::resume(&mut app);
    run_frames(&mut app, 2);
    let open = app.inspect.open.as_ref().expect("open");
    assert!(open.gone_since.is_none() && open.ghost.is_none());
}

#[test]
fn the_header_and_the_body_say_when_an_absent_subject_started() {
    let (mut app, fake) = fake_app();
    let key = key_in(crate::rewind::live(&app).snapshot, UVICORN);
    seek_to(&mut app, &fake, 200);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let open = app.inspect.open.as_ref().expect("open");
    let said = rewind_view::absent(&app, open).expect("rewound");
    assert!(
        said.text.starts_with("Not started yet at "),
        "{}",
        said.text
    );
    let from = said.jump.expect("a time to jump to");
    assert!(from > fake.ago(200) && from < fake.now);
    let model = super::header_model::model(&app, open, State::Absent);
    assert_eq!(model.subtitle, said.text);
    assert!(model.as_of.is_some());
    assert_eq!(model.chips[0].0, "Not running then");
}

#[test]
fn a_subject_that_ended_before_t_says_how_long_before() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), VITE);
    seek_to(&mut app, &fake, 30);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let open = app.inspect.open.as_ref().expect("open");
    assert_eq!(scope::state(open, &app), State::Absent);
    let said = rewind_view::absent(&app, open).expect("rewound");
    assert!(said.text.starts_with("Ended "), "{}", said.text);
    assert!(said.text.contains(" before "), "{}", said.text);
    let last = said.jump.expect("last seen");
    assert!(last < fake.ago(30));
}

#[test]
fn the_disk_tab_works_on_live_keys_only() {
    let (mut app, fake) = fake_app();
    let id = |app: &SweepLoomApp, pid: u32| {
        let found = app
            .sessions
            .iter()
            .find(|s| s.processes.iter().any(|k| k.pid == pid));
        found.expect("session").id
    };
    let claude = id(&app, 9500);
    seek_to(&mut app, &fake, 200);
    let vite = id(&app, VITE);
    let extra = ProcessKey::new(7777, Some(SystemTime::now() - Duration::from_secs(5)));
    let stash = app.rewind_stash_for_tests().expect("rewound");
    let live = stash
        .sessions
        .iter_mut()
        .find(|s| s.id == claude)
        .expect("live");
    live.processes.push(extra);
    app.inspect
        .open(Subject::Session(claude), InspectTab::Disk, None);
    let open = app.inspect.open.as_ref().expect("open");
    assert!(
        !scope::keys(open, &app).contains(&extra),
        "the moment lacks it"
    );
    assert!(scope::job_keys(open, &app).contains(&extra), "live has it");
    run_frames(&mut app, 3);
    assert!(app.inspect.disk.cache.contains_key(&extra));
    // Vite was shown at -3:20 but is gone now: the job has nothing to read.
    app.inspect.close();
    app.inspect
        .open(Subject::Session(vite), InspectTab::Disk, None);
    run_frames(&mut app, 3);
    assert!(app.inspect.disk.cache.is_empty(), "no stale key was probed");
}

#[test]
fn the_charts_of_a_process_the_rings_lost_use_its_tail_and_mark_the_moment() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), VITE);
    let tail = crate::rewind::proc_tail(&app, key).expect("tail").clone();
    let (cpu, ram) = view::traces(&app, key);
    assert_eq!(cpu.values, tail.spark);
    assert_eq!(cpu.mark, Some(1.0), "the series ends at the moment shown");
    assert!(ram.values.is_empty());
}

#[test]
fn a_ring_is_marked_where_the_moment_falls_along_it() {
    let (mut app, fake) = fake_app();
    let process = app
        .snapshot
        .as_ref()
        .and_then(|s| s.processes.iter().find(|p| p.pid == 9500))
        .expect("claude")
        .clone();
    let base = fake.ago(10);
    for i in 0..5_u64 {
        let mut sample = process.clone();
        sample.cpu_percent = i as f32;
        app.history
            .record(std::slice::from_ref(&sample), base + Duration::from_secs(i));
    }
    let key = process.key;
    assert_eq!(view::traces(&app, key).0.mark, None, "no mark while live");
    seek_to(&mut app, &fake, 8);
    let mark = view::traces(&app, key).0.mark.expect("marked");
    assert!(
        (mark - 0.5).abs() < 1e-6,
        "3 of 5 samples are at or before: {mark}"
    );
}

#[test]
fn stop_in_the_inspector_goes_back_to_live_and_asks_about_the_live_process() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), 9500);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let mut open = app.inspect.open.take().expect("open");
    let ctx = egui::Context::default();
    let kept = apply::run(&ctx, &mut app, &mut open, vec![Action::ConfirmStop(true)]);
    assert!(kept && !app.rewind.is_rewound(), "it went back to live");
    assert!(open.confirm_stop, "claude runs now: the question opens");
}

#[test]
fn stop_on_a_process_that_is_gone_now_says_so_and_opens_nothing() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), VITE);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let mut open = app.inspect.open.take().expect("open");
    let ctx = egui::Context::default();
    let _ = apply::run(&ctx, &mut app, &mut open, vec![Action::ConfirmStop(true)]);
    assert!(!app.rewind.is_rewound());
    assert!(!open.confirm_stop);
    let said = open.note.clone().unwrap_or_default();
    assert!(
        said.starts_with("node.exe (pid 9200) is not running now"),
        "{said}"
    );
    assert!(said.contains("(exited "), "{said}");
}

#[test]
fn no_stop_runs_while_the_timeline_is_rewound() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let key = key_in(app.snapshot.as_ref(), 9500);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let mut open = app.inspect.open.take().expect("open");
    open.confirm_stop = true;
    let ctx = egui::Context::default();
    let _ = apply::run(&ctx, &mut app, &mut open, vec![Action::Stop(vec![key])]);
    assert!(app.pending_force.is_none(), "nothing was asked to stop");
    assert_eq!(
        app.action_message.as_deref(),
        Some("Back to live. Check the process and confirm again.")
    );
}

#[test]
fn details_copied_while_rewound_end_with_the_timeline_suffix_and_live_ones_do_not() {
    let (mut app, fake) = fake_app();
    let key = key_in(app.snapshot.as_ref(), 9500);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let live = view_suffix(&app, key);
    assert_eq!(live, None);
    seek_to(&mut app, &fake, 134);
    let suffix = view_suffix(&app, key).expect("rewound");
    assert!(suffix.starts_with("As of "), "{suffix}");
    assert!(suffix.ends_with("(SweepLoom timeline)"), "{suffix}");
}

fn view_suffix(app: &SweepLoomApp, key: ProcessKey) -> Option<String> {
    let open = app.inspect.open.as_ref().expect("open");
    let process = scope::process_of(app, key).expect("process");
    view::process_view(app, open, process, State::Running).copy_suffix
}

#[test]
fn the_back_to_live_action_resumes_and_seek_moves_the_timeline() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 100);
    let key = key_in(app.snapshot.as_ref(), 9500);
    app.inspect
        .open(Subject::Process(key), InspectTab::Overview, None);
    let mut open = app.inspect.open.take().expect("open");
    let ctx = egui::Context::default();
    let _ = apply::run(&ctx, &mut app, &mut open, vec![Action::Seek(fake.ago(50))]);
    crate::rewind::frame(&mut app, &ctx);
    assert_eq!(crate::rewind::shown_at(&app), Some(fake.ago(50)));
    let _ = apply::run(&ctx, &mut app, &mut open, vec![Action::BackToLive]);
    assert!(!app.rewind.is_rewound());
}
