//! Headless tests of the Watch screens: drawing at several sizes, filters,
//! badges and the empty states.

use eframe::egui::{self, Pos2, Rect, vec2};

use super::types::{AlertState, Severity};
use super::ui_alerts::{counts, visible};
use super::ui_state::{SevFilter, UiState};
use super::{Watch, WatchView, demo};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::BadgeKind;

fn app_with_alerts() -> SweepLoomApp {
    let mut app = crate::app::for_layout_tests();
    app.watch.inject_fake(demo::alerts(&[], &[]));
    app
}

fn draw(app: &mut SweepLoomApp, width: f32, height: f32) -> egui::Context {
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
    }
    ctx
}

#[test]
fn the_alerts_tab_draws_at_every_size_with_and_without_a_selection() {
    for (w, h) in [
        (1360.0, 860.0),
        (1100.0, 700.0),
        (880.0, 600.0),
        (700.0, 520.0),
    ] {
        let mut app = app_with_alerts();
        app.nav = Nav::Watch;
        app.watch.set_view(WatchView::Alerts);
        draw(&mut app, w, h);
        let id = app.watch.alerts()[0].id;
        app.watch.select(id);
        draw(&mut app, w, h);
        app.watch.ui.dismissed = true;
        draw(&mut app, w, h);
    }
}

#[test]
fn the_rules_tab_draws_at_every_size_and_pane() {
    for (w, h) in [(1360.0, 860.0), (880.0, 600.0), (700.0, 520.0)] {
        let mut app = app_with_alerts();
        app.nav = Nav::Watch;
        app.watch.set_view(WatchView::Rules);
        app.watch.ui.rule = super::by_id("net.beacon").map(|rule| rule.id);
        draw(&mut app, w, h);
        app.watch.ui.rule_detail = true;
        draw(&mut app, w, h);
        app.watch.ui.confirm_clear = true;
        app.watch.ui.can_see = true;
        draw(&mut app, w, h);
        app.watch.ui.pane = super::ui_state::RulesPane::Mutes;
        draw(&mut app, w, h);
        let id = app.watch.alerts()[0].id;
        app.watch.mute(id, true);
        draw(&mut app, w, h);
    }
}

#[test]
fn an_empty_engine_draws_the_empty_state_and_no_badge() {
    let mut app = crate::app::for_layout_tests();
    app.nav = Nav::Watch;
    draw(&mut app, 1360.0, 860.0);
    assert!(super::sidebar_badge(&app).is_none());
    let (tabs, _) = super::top_tabs(&app);
    assert!(tabs.iter().all(|tab| tab.badge.is_none()));
}

#[test]
fn badges_count_new_high_and_medium_alerts() {
    let mut app = app_with_alerts();
    // Fixtures: 3 High (New), the beacon (Medium, New), AnyDesk (Medium, Seen),
    // two Low and one dismissed Medium.
    let badge = super::sidebar_badge(&app).expect("new alerts show a badge");
    assert_eq!(badge.text, "4");
    assert_eq!(badge.kind, BadgeKind::Warn);
    let (tabs, _) = super::top_tabs(&app);
    assert_eq!(tabs[0].badge, Some(badge));
    assert!(tabs[1].badge.is_none());
    app.watch.mark_all_seen();
    assert!(super::sidebar_badge(&app).is_none());
}

#[test]
fn filters_sort_and_search_the_list() {
    let app = app_with_alerts();
    let alerts = app.watch.alerts();
    let mut state = UiState::default();
    let order = visible(alerts, &state);
    assert_eq!(order.len(), 7, "the dismissed alert is hidden");
    assert!(
        order
            .windows(2)
            .all(|w| alerts[w[0]].severity >= alerts[w[1]].severity)
    );
    state.dismissed = true;
    assert_eq!(visible(alerts, &state).len(), 8);
    state.dismissed = false;
    state.sev = SevFilter::Only(Severity::High);
    assert_eq!(visible(alerts, &state).len(), 3);
    state.sev = SevFilter::All;
    state.family = Some(super::Family::Files);
    assert!(
        visible(alerts, &state)
            .iter()
            .all(|at| alerts[*at].rule.family == super::Family::Files)
    );
    state.family = None;
    state.search = "ANYDESK".to_owned();
    assert_eq!(visible(alerts, &state).len(), 1);
    let c = counts(alerts);
    assert_eq!((c.high, c.medium, c.low, c.dismissed), (3, 2, 2, 1));
    assert_eq!(c.new, 6);
}

#[test]
fn a_dismissed_alert_returns_when_restored_and_leaves_the_badge_when_dismissed() {
    let mut app = app_with_alerts();
    let id = app.watch.alerts()[0].id;
    let before = app.watch.new_count();
    app.watch.dismiss(id);
    assert_eq!(app.watch.new_count(), before - 1);
    assert!(app.watch.alert(id).unwrap().state.is_dismissed());
    app.watch.restore(id);
    assert_eq!(app.watch.alert(id).unwrap().state, AlertState::Seen);
}

#[test]
fn the_inert_engine_has_no_toast_no_badge_and_no_alerts() {
    let mut app = crate::app::for_tests();
    app.watch = Watch::inert();
    assert!(super::sidebar_badge(&app).is_none());
    assert!(app.watch.alerts().is_empty());
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| super::toast(ctx, &mut app));
}

#[test]
fn the_packages_tab_still_draws_the_advisories_screen() {
    let mut app = crate::app::for_layout_tests();
    app.nav = Nav::Watch;
    app.watch.set_view(WatchView::Packages);
    draw(&mut app, 1360.0, 860.0);
    assert!(app.advisory.rx.is_none(), "drawing must not start a check");
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn frame(ctx: &egui::Context, app: &mut SweepLoomApp, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
        events,
        ..egui::RawInput::default()
    };
    let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
}

#[test]
fn arrows_move_the_selection_and_delete_dismisses_with_undo() {
    let mut app = app_with_alerts();
    app.nav = Nav::Watch;
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(egui::Key::ArrowDown)]);
    let first = app.watch.selected().expect("down selects the first alert");
    assert_eq!(app.watch.alert(first).unwrap().severity, Severity::High);
    frame(&ctx, &mut app, vec![key(egui::Key::ArrowDown)]);
    let second = app.watch.selected().unwrap();
    assert_ne!(first, second);
    frame(&ctx, &mut app, vec![key(egui::Key::ArrowUp)]);
    assert_eq!(app.watch.selected(), Some(first));
    frame(&ctx, &mut app, vec![key(egui::Key::Delete)]);
    assert!(app.watch.alert(first).unwrap().state.is_dismissed());
    assert!(app.watch.ui.undo_until.is_some());
}

#[test]
fn keys_do_nothing_while_the_inspector_is_open() {
    let mut app = app_with_alerts();
    app.nav = Nav::Watch;
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![]);
    let subject = crate::inspect::Subject::Process(sweeploom_core::ProcessKey::new(1, None));
    app.inspect
        .open(subject, crate::inspect::InspectTab::Overview, None);
    assert!(app.inspect.is_open());
    frame(&ctx, &mut app, vec![key(egui::Key::ArrowDown)]);
    assert_eq!(app.watch.selected(), None);
}
