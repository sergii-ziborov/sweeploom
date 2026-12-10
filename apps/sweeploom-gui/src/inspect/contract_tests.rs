//! Hooks other modals use: the Watch alert action, `net_mut`, `focus`, and the
//! keyboard rules while a node modal sits on top.

use std::time::Instant;

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};

use super::tests::{app_with, key};
use super::*;
use crate::nav::Nav;
use crate::netview::{NodeOpen, NodeRef, NodeTab};
use crate::watch::AlertId;

fn node() -> NodeOpen {
    NodeOpen {
        node: NodeRef::Service {
            label: "HTTPS".to_owned(),
        },
        back: None,
        tab: NodeTab::Details,
        bytes: false,
        loopback: false,
        opened_at: Instant::now(),
        serial: 1,
    }
}

/// Run one frame with `events` and call `body` inside it.
fn in_frame(events: Vec<Event>, body: impl FnOnce(&egui::Context)) {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 860.0))),
        events,
        ..egui::RawInput::default()
    };
    let mut body = Some(body);
    let _ = ctx.run(input, |ctx| {
        if let Some(body) = body.take() {
            body(ctx);
        }
    });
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

#[test]
fn an_alert_action_closes_the_inspector_and_lands_on_watch() {
    let process = fixtures::process(7, "node");
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.nav = Nav::Watch;
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    let id = AlertId::new("net.beacon", "updater.exe", "203.0.113.7");
    let ctx = egui::Context::default();
    let mut open = app.inspect.open.take().expect("open");
    let keep = apply::run(&ctx, &mut app, &mut open, vec![Action::Alert(id)]);
    assert!(!keep, "the modal must not be put back over Watch");
    assert!(!app.inspect.is_open());
    assert_eq!(app.nav, Nav::Watch);
    assert_eq!(app.watch.selected(), Some(id));
}

#[test]
fn net_mut_reaches_the_open_inspectors_network_state() {
    let mut inspect = Inspect::default();
    assert!(inspect.net().is_none() && inspect.net_mut().is_none());
    inspect.open(Subject::Process(key(1)), InspectTab::Network, None);
    inspect.net_mut().expect("open").node = Some(node());
    assert!(inspect.net().is_some_and(|net| net.node.is_some()));
    inspect.close();
    assert!(inspect.net().is_none());
}

#[test]
fn focus_narrows_the_scope_and_shows_the_overview() {
    let mut inspect = Inspect::default();
    inspect.focus(key(3));
    assert!(
        !inspect.is_open(),
        "focus on a closed Inspector does nothing"
    );
    inspect.open(Subject::Process(key(1)), InspectTab::Network, None);
    inspect.focus(key(3));
    let open = inspect.open.as_ref().expect("open");
    assert_eq!(open.scope, Scope::One(key(3)));
    assert_eq!(open.tab, InspectTab::Overview);
    assert!(!open.confirm_stop);
}

#[test]
fn the_keyboard_rules_stand_down_under_a_node_modal() {
    let mut open = Open::new(Subject::Process(key(1)), InspectTab::Network, None);
    open.confirm_stop = true;
    let mut actions = Vec::new();
    in_frame(vec![press(Key::Escape, Modifiers::NONE)], |ctx| {
        keys::escape(ctx, &open, &mut actions);
    });
    assert!(matches!(actions.as_slice(), [Action::ConfirmStop(false)]));
    open.net.node = Some(node());
    for event in [
        press(Key::Escape, Modifiers::NONE),
        press(Key::Num3, Modifiers::COMMAND),
    ] {
        let mut actions = Vec::new();
        in_frame(vec![event], |ctx| {
            keys::escape(ctx, &open, &mut actions);
            keys::shortcuts(ctx, &open, &mut actions);
        });
        assert!(actions.is_empty(), "{actions:?}");
    }
    open.net.node = None;
    let mut actions = Vec::new();
    in_frame(vec![press(Key::Num3, Modifiers::COMMAND)], |ctx| {
        keys::shortcuts(ctx, &open, &mut actions);
    });
    assert!(matches!(
        actions.as_slice(),
        [Action::Tab(InspectTab::Disk)]
    ));
}

#[test]
fn the_header_shows_an_alert_chip_for_alerts_about_the_process() {
    let process = fixtures::process(7, "node");
    let other = fixtures::process(8, "other");
    let mut app = app_with(vec![process.clone(), other.clone()], Vec::new());
    let alerts = crate::watch::demo::alerts(&[(process.key, "node".to_owned())], &[]);
    app.watch.inject_fake(alerts);
    let chip = |app: &mut crate::app::SweepLoomApp, key| {
        app.inspect
            .open(Subject::Process(key), InspectTab::Overview, None);
        let open = app.inspect.open.as_ref().expect("open");
        let model = header_model::model(app, open, scope::state(open, app));
        model.alert
    };
    let (text, tone, id) = chip(&mut app, process.key).expect("a chip for the beacon owner");
    assert_eq!(text, "1 alert");
    assert_eq!(tone, crate::theme::Tone::Caution, "the beacon is Medium");
    assert_eq!(app.watch.alert(id).map(|a| a.rule.id), Some("net.beacon"));
    assert!(chip(&mut app, other.key).is_none(), "no alert, no chip");
}
