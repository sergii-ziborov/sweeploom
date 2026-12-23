//! State machine: open, replace, close, scope, exited subjects and the Esc rules.

use std::sync::Arc;
use std::time::{Instant, SystemTime};

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};
use sweeploom_core::{ProcessKey, ProcessSnapshot, SessionId};

use super::disk_job::DiskJob;
use super::io_track::IoTrack;
use super::*;
use crate::app::SweepLoomApp;

pub(super) fn key(pid: u32) -> ProcessKey {
    ProcessKey {
        pid,
        started_at_unix_ms: 1,
    }
}

/// An app whose snapshot holds `processes` and whose probes never touch the OS.
pub(super) fn app_with(
    processes: Vec<ProcessSnapshot>,
    sessions: Vec<sweeploom_core::LiveSession>,
) -> SweepLoomApp {
    let mut app = crate::app::for_tests();
    if let Some(snapshot) = &mut app.snapshot {
        snapshot.processes = processes;
        snapshot.captured_at = SystemTime::now();
    }
    app.sessions = sessions;
    app.inspect.disk = DiskJob::with_runner(Arc::new(|_, _, _| {}), true);
    app.inspect.io = IoTrack::with_runner(Arc::new(|_| Vec::new()), true);
    app
}

/// Run one frame of the modal. Two passes, like a real first frame.
pub(super) fn frame(
    ctx: &egui::Context,
    app: &mut SweepLoomApp,
    events: Vec<Event>,
) -> egui::FullOutput {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 860.0));
    let input = egui::RawInput {
        screen_rect: Some(screen),
        events,
        ..egui::RawInput::default()
    };
    ctx.run(input, |ctx| show(ctx, app))
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn one_process(pid: u32) -> (ProcessSnapshot, SweepLoomApp) {
    let process = super::fixtures::process(pid, "node");
    let app = app_with(vec![process.clone()], Vec::new());
    (process, app)
}

#[test]
fn direct_flow_links_open_the_table_not_the_map() {
    let mut inspect = Inspect::default();
    let flow = crate::netview::FlowKey {
        owner: key(1),
        proto: sweeploom_core::NetProto::Tcp,
        local: "127.0.0.1:10000".parse().unwrap(),
        remote: Some("127.0.0.1:443".parse().unwrap()),
    };
    inspect.open_flow(key(1), flow, None);
    assert_eq!(
        inspect.open.as_ref().map(|open| open.net.view),
        Some(crate::netview::ModalView::Flows)
    );
}

#[test]
fn open_replace_and_close() {
    let mut inspect = Inspect::default();
    assert!(!inspect.wants_live());
    inspect.open(Subject::Process(key(1)), InspectTab::Network, None);
    assert!(inspect.wants_live());
    assert_eq!(
        inspect.open.as_ref().map(|open| open.net.view),
        Some(crate::netview::ModalView::Map),
        "Network opens on the visual Sankey map"
    );
    inspect.open_filtered(Subject::Process(key(1)), "port:80".to_owned(), None);
    assert_eq!(
        inspect.open.as_ref().map(|open| open.net.view),
        Some(crate::netview::ModalView::Flows),
        "a direct filter link opens the matching flow rows"
    );
    assert_eq!(
        inspect.open.as_ref().map(|o| o.net.filter.as_str()),
        Some("port:80")
    );
    // Same subject keeps the Network state; another subject starts clean.
    inspect.open(Subject::Process(key(1)), InspectTab::Overview, None);
    assert_eq!(
        inspect.open.as_ref().map(|o| o.net.filter.as_str()),
        Some("port:80")
    );
    inspect.open(Subject::Process(key(2)), InspectTab::Overview, None);
    assert_eq!(
        inspect.open.as_ref().map(|o| o.net.filter.as_str()),
        Some("")
    );
    inspect.close();
    assert!(!inspect.is_open() && !inspect.wants_live());
}

#[test]
fn the_explicit_tab_wins() {
    let mut inspect = Inspect::default();
    inspect.open(Subject::Process(key(1)), InspectTab::Disk, None);
    assert_eq!(inspect.open.as_ref().map(|o| o.tab), Some(InspectTab::Disk));
    inspect.open(Subject::Process(key(1)), InspectTab::Overview, None);
    assert_eq!(
        inspect.open.as_ref().map(|o| o.tab),
        Some(InspectTab::Overview)
    );
}

#[test]
fn close_clears_the_disk_cache_and_the_probe() {
    let mut inspect = Inspect::default();
    inspect.open(Subject::Process(key(1)), InspectTab::Disk, None);
    inspect.inject_fake_disk(
        key(1),
        DiskEntry {
            listing: sweeploom_procio::Listing::Gone,
            at: Instant::now(),
        },
    );
    assert!(!inspect.disk.cache.is_empty());
    inspect.close();
    assert!(inspect.disk.cache.is_empty());
}

#[test]
fn scope_and_subject_actions_apply() {
    let (process, mut app) = one_process(7);
    let other = super::fixtures::process(8, "esbuild");
    let session = super::fixtures::session(5, &[&process, &other]);
    app.snapshot.as_mut().unwrap().processes.push(other.clone());
    app.sessions = vec![session];
    app.inspect
        .open(Subject::Session(SessionId(5)), InspectTab::Overview, None);
    assert_eq!(
        app.inspect.scope_keys(&app).len(),
        2,
        "All covers every member"
    );
    let ctx = egui::Context::default();
    let mut open = app.inspect.open.take().unwrap();
    apply::run(
        &ctx,
        &mut app,
        &mut open,
        vec![Action::Scope(Scope::One(other.key))],
    );
    app.inspect.open = Some(open);
    assert_eq!(app.inspect.scope_keys(&app), vec![other.key]);
    let mut open = app.inspect.open.take().unwrap();
    apply::run(
        &ctx,
        &mut app,
        &mut open,
        vec![Action::Subject(Subject::Process(process.key), Scope::All)],
    );
    assert_eq!(open.subject, Subject::Process(process.key));
    assert!(open.last.is_none(), "a new subject forgets the old one");
}

#[test]
fn a_subject_that_leaves_keeps_its_last_sample_and_gets_a_ghost() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    frame(&ctx, &mut app, Vec::new());
    assert!(app.inspect.open.as_ref().unwrap().last.is_some());
    app.snapshot.as_mut().unwrap().processes.clear();
    app.snapshot.as_mut().unwrap().captured_at = SystemTime::now();
    frame(&ctx, &mut app, Vec::new());
    let open = app.inspect.open.as_ref().expect("the modal stays");
    assert!(open.gone_since.is_some());
    assert_eq!(open.ghost.as_ref().map(|g| g.pid), Some(7));
    assert!(open.last.is_some(), "the last sample is kept");
    assert!(matches!(scope::state(open, &app), scope::State::Gone(_)));
}

#[test]
fn take_and_put_back_keep_everything() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Disk, None);
    if let Some(open) = &mut app.inspect.open {
        open.disk_ui.filter = "src".to_owned();
        open.confirm_stop = true;
    }
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, Vec::new());
    let open = app.inspect.open.as_ref().unwrap();
    assert_eq!(open.tab, InspectTab::Disk);
    assert_eq!(open.disk_ui.filter, "src");
    assert!(open.confirm_stop);
}

#[test]
fn escape_closes_when_nothing_else_wants_it() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.inspect.is_open());
}

#[test]
fn escape_cancels_the_stop_confirmation_first() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    app.inspect.open.as_mut().unwrap().confirm_stop = true;
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    let open = app.inspect.open.as_ref().expect("still open");
    assert!(!open.confirm_stop);
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.inspect.is_open(), "a second Esc closes");
}

#[test]
fn escape_in_a_focused_filter_clears_it_then_unfocuses_without_closing() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Disk, None);
    app.inspect.open.as_mut().unwrap().disk_ui.filter = "abc".to_owned();
    frame(&ctx, &mut app, Vec::new());
    let field = egui::Id::new("inspect-disk-filter");
    ctx.memory_mut(|memory| memory.request_focus(field));
    frame(&ctx, &mut app, Vec::new());
    assert_eq!(ctx.memory(|m| m.focused()), Some(field));
    // First Esc: the text goes, the field keeps focus, the modal stays.
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut app, Vec::new());
    let open = app
        .inspect
        .open
        .as_ref()
        .expect("Esc in a field must not close the modal");
    assert!(
        open.disk_ui.filter.is_empty(),
        "the first Esc clears the text"
    );
    assert_eq!(ctx.memory(|m| m.focused()), Some(field));
    // Second Esc: the empty field lets go; the modal still stays.
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut app, Vec::new());
    assert!(app.inspect.is_open(), "the second Esc only unfocuses");
    assert_ne!(ctx.memory(|m| m.focused()), Some(field));
    // Third Esc closes.
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.inspect.is_open());
}
#[test]
fn command_digits_pick_tabs() {
    let (process, mut app) = one_process(7);
    let ctx = egui::Context::default();
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![press(Key::Num2, Modifiers::COMMAND)]);
    assert_eq!(app.inspect.open.as_ref().unwrap().tab, InspectTab::Network);
    frame(&ctx, &mut app, vec![press(Key::Tab, Modifiers::COMMAND)]);
    assert_eq!(app.inspect.open.as_ref().unwrap().tab, InspectTab::Disk);
    frame(
        &ctx,
        &mut app,
        vec![press(Key::Tab, Modifiers::COMMAND | Modifiers::SHIFT)],
    );
    assert_eq!(app.inspect.open.as_ref().unwrap().tab, InspectTab::Network);
}

#[test]
fn the_modal_sizes_follow_the_window() {
    let small = modal::size_for(vec2(880.0, 600.0));
    assert_eq!(small, vec2(760.0, 520.0));
    let big = modal::size_for(vec2(3000.0, 2000.0));
    assert_eq!(big, vec2(1280.0, 920.0));
    let mid = modal::size_for(vec2(1360.0, 860.0));
    assert!((mid.x - 1169.6).abs() < 0.1 && (mid.y - 739.6).abs() < 0.1);
}
