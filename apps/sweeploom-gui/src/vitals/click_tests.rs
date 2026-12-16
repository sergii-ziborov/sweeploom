//! Modal behaviour (addendum 4.2, 11.3): Esc, Esc with the Inspector on top, a click outside,
//! Ctrl+1..4, Up/Down and Enter on a row, and the modal following the screen it was opened on.

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};

use super::{Focus, Tab, Vital};
use crate::app::SweepLoomApp;
use crate::chrome::layout_fixtures::busy_app;
use crate::nav::Nav;

const WINDOW: egui::Vec2 = vec2(1360.0, 860.0);

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::default()
    }
}

/// One frame as the app draws it: the metric tick, then the whole window.
fn frame(app: &mut SweepLoomApp, ctx: &egui::Context, events: Vec<Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
        events,
        ..egui::RawInput::default()
    };
    let _ = ctx.run(input, |ctx| {
        super::tick(app, ctx);
        crate::chrome::draw(ctx, app);
    });
}

fn opened(vital: Vital, tab: Option<Tab>) -> (SweepLoomApp, egui::Context) {
    let mut app = busy_app(16);
    app.nav = Nav::Overview;
    app.vitals
        .open(vital, tab, Focus::None, None, Nav::Overview);
    let pids = super::fake::biggest_pids(&app);
    app.vitals.adopt_pids(&pids);
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    (app, ctx)
}

#[test]
fn esc_closes_the_modal_and_the_screen_stays() {
    let (mut app, ctx) = opened(Vital::Memory, None);
    assert!(app.vitals.is_open());
    frame(&mut app, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.vitals.is_open());
    assert_eq!(app.nav, Nav::Overview);
}

#[test]
fn esc_with_the_inspector_on_top_closes_only_the_inspector() {
    let (mut app, ctx) = opened(Vital::Cpu, Some(Tab::Apps));
    let key = app
        .snapshot
        .as_ref()
        .map(|s| s.processes[0].key)
        .expect("fixture processes");
    app.inspect.open_over(
        crate::inspect::Subject::Process(key),
        crate::inspect::InspectTab::Overview,
        None,
    );
    // egui ranks a new modal layer from its second frame on, as a person needs anyway.
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.inspect.is_open() && app.inspect.is_over());
    frame(&mut app, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.inspect.is_open(), "the Inspector on top closes first");
    assert!(app.vitals.is_open(), "the metric modal stays under it");
}

#[test]
fn a_click_outside_the_modal_closes_it() {
    let (mut app, ctx) = opened(Vital::Disk, None);
    let at = Pos2::new(6.0, WINDOW.y - 6.0);
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(&mut app, &ctx, vec![Event::PointerMoved(at), button(true)]);
    frame(&mut app, &ctx, vec![button(false)]);
    frame(&mut app, &ctx, Vec::new());
    assert!(!app.vitals.is_open());
}

#[test]
fn ctrl_numbers_switch_tabs_inside_the_modal() {
    let (mut app, ctx) = opened(Vital::Cpu, None);
    frame(&mut app, &ctx, vec![press(Key::Num3, ctrl())]);
    assert_eq!(app.vitals.current(), Some((Vital::Cpu, Tab::Details)));
    frame(&mut app, &ctx, vec![press(Key::Num4, ctrl())]);
    assert_eq!(app.vitals.current(), Some((Vital::Cpu, Tab::Apps)));
    frame(&mut app, &ctx, vec![press(Key::Num1, ctrl())]);
    assert_eq!(app.vitals.current(), Some((Vital::Cpu, Tab::Overview)));
    assert_eq!(
        app.nav,
        Nav::Overview,
        "the shortcut did not reach the screen tabs"
    );
}

#[test]
fn ctrl_four_opens_the_npu_tab_of_the_gpu_modal() {
    let (mut app, ctx) = opened(Vital::Gpu, None);
    assert!(app.vitals.npu_present());
    frame(&mut app, &ctx, vec![press(Key::Num4, ctrl())]);
    assert_eq!(app.vitals.current(), Some((Vital::Gpu, Tab::Npu)));
    frame(&mut app, &ctx, vec![press(Key::Num2, ctrl())]);
    assert_eq!(app.vitals.current(), Some((Vital::Gpu, Tab::Engines)));
}

#[test]
fn an_npu_row_opens_the_inspector_for_its_process() {
    let (mut app, ctx) = opened(Vital::Gpu, Some(Tab::Npu));
    assert!(app.vitals.view.rows >= 2, "the NPU lists its two processes");
    app.vitals.view.selected = Some(0);
    frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
    frame(&mut app, &ctx, Vec::new());
    assert!(app.inspect.is_open() && app.inspect.is_over());
}

#[test]
fn down_then_enter_opens_the_inspector_over_the_modal() {
    let (mut app, ctx) = opened(Vital::Memory, Some(Tab::Apps));
    assert!(app.vitals.view.rows > 0, "the table reported its rows");
    frame(&mut app, &ctx, vec![press(Key::ArrowDown, Modifiers::NONE)]);
    frame(&mut app, &ctx, vec![press(Key::ArrowDown, Modifiers::NONE)]);
    assert_eq!(app.vitals.view.selected, Some(1));
    frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
    assert!(app.inspect.is_open() && app.inspect.is_over());
    assert!(app.vitals.is_open());
}

#[test]
fn every_row_table_of_every_modal_opens_the_inspector_on_enter() {
    let cases = [
        (Vital::Cpu, Tab::Apps),
        (Vital::Memory, Tab::Apps),
        (Vital::Gpu, Tab::Apps),
        (Vital::Gpu, Tab::Npu),
        (Vital::Idle, Tab::Overview),
    ];
    for (vital, tab) in cases {
        let (mut app, ctx) = opened(vital, Some(tab));
        app.vitals.view.selected = Some(0);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        frame(&mut app, &ctx, Vec::new());
        if app.vitals.view.rows > 0 {
            assert!(app.inspect.is_open(), "{vital:?}/{tab:?}");
        }
    }
}

#[test]
fn a_session_focus_preselects_its_row() {
    let mut app = busy_app(16);
    app.nav = Nav::Overview;
    let session = app.sessions[4].id;
    app.vitals.open(
        Vital::Memory,
        Some(Tab::Apps),
        Focus::Session(session),
        None,
        Nav::Overview,
    );
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, Vec::new());
    assert!(app.vitals.view.sessions, "a session focus lists sessions");
    assert!(
        app.vitals.view.selected.is_some(),
        "and selects that session's row"
    );
}
