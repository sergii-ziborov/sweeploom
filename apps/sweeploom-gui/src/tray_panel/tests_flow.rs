//! Tests of the panel body and the open/close state: keys, focus loss, mnemonics, the re-open
//! guard and shot expiry (I.1 #10). Headless, like `tests.rs`, whose helpers they share.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, ViewportClass};

use super::actions::Action;
use super::model::PanelInput;
use super::tests::{input, screen, themed, two_drives, unlocked};
use super::view::{Close, body};
use super::{PxPos, PxRect, TrayPanel};
use crate::screens::VaultStatus;

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Run one frame of the panel body with `events`; `focused` is the window's focus state.
fn frame(
    panel: &mut TrayPanel,
    panel_input: &PanelInput,
    events: Vec<Event>,
    focused: Option<bool>,
) -> super::view::Outcome {
    let ctx = themed();
    let mut raw = screen(480.0);
    raw.events = events;
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .focused = focused;
    let mut out = None;
    let _ = ctx.run(raw, |ctx| {
        out = Some(body(ctx, ViewportClass::Immediate, panel, panel_input));
    });
    out.expect("the body ran")
}

#[test]
fn escape_closes_the_panel() {
    let mut panel = TrayPanel::default();
    let panel_input = input(unlocked(), two_drives(), false);
    let out = frame(&mut panel, &panel_input, vec![key(Key::Escape)], Some(true));
    assert_eq!(out.close, Some(Close::Dismissed));
    let quiet = frame(&mut panel, &panel_input, Vec::new(), Some(true));
    assert_eq!((quiet.close, quiet.action), (None, None));
}

#[test]
fn losing_focus_after_having_it_closes_and_arms_the_guard() {
    let mut panel = TrayPanel::default();
    let panel_input = input(unlocked(), two_drives(), false);
    assert_eq!(
        frame(&mut panel, &panel_input, Vec::new(), Some(true)).close,
        None
    );
    let lost = frame(&mut panel, &panel_input, Vec::new(), Some(false));
    assert_eq!(lost.close, Some(Close::FocusLost));
}

#[test]
fn mnemonics_and_enter_choose_actions() {
    let mut panel = TrayPanel::default();
    let panel_input = input(unlocked(), two_drives(), false);
    for (letter, want) in [
        (Key::Q, Action::Quit),
        (Key::O, Action::ToggleWindow),
        (Key::L, Action::LockToggle),
        (Key::F, Action::QuickFill),
        (Key::S, Action::SyncAll),
    ] {
        let out = frame(&mut panel, &panel_input, vec![key(letter)], Some(true));
        assert_eq!(out.action, Some(want), "{letter:?}");
    }
    let down = frame(
        &mut panel,
        &panel_input,
        vec![key(Key::ArrowDown)],
        Some(true),
    );
    assert_eq!(down.action, None);
    assert_eq!(panel.pick, Some(0));
    let enter = frame(&mut panel, &panel_input, vec![key(Key::Enter)], Some(true));
    assert_eq!(enter.action, Some(Action::QuickFill));
}

const ICON: PxRect = PxRect {
    x: 1700,
    y: 1040,
    w: 24,
    h: 40,
};
const ON_ICON: PxPos = PxPos { x: 1710, y: 1050 };

#[test]
fn a_right_click_opens_and_the_next_one_closes() {
    let mut panel = TrayPanel::default();
    let t0 = Instant::now();
    panel.on_panel_click(t0, ICON, ON_ICON);
    assert!(panel.is_open());
    panel.on_panel_click(t0 + Duration::from_secs(2), ICON, ON_ICON);
    assert!(!panel.is_open());
}

#[test]
fn a_click_right_after_a_focus_loss_close_does_not_reopen_the_panel() {
    let mut panel = TrayPanel::default();
    let t0 = Instant::now();
    panel.on_panel_click(t0, ICON, ON_ICON);
    panel.close(t0 + Duration::from_secs(3), true);
    let closed = t0 + Duration::from_secs(3);
    panel.on_panel_click(closed + Duration::from_millis(150), ICON, ON_ICON);
    assert!(
        !panel.is_open(),
        "the click that took focus must not reopen it"
    );
    assert!(!panel.allow_toggle(closed + Duration::from_millis(150), ICON, ON_ICON));
    panel.on_panel_click(closed + Duration::from_millis(600), ICON, ON_ICON);
    assert!(panel.is_open());
}

#[test]
fn a_left_click_toggles_the_window_unless_the_panel_is_open() {
    let mut panel = TrayPanel::default();
    let t0 = Instant::now();
    assert!(panel.allow_toggle(t0, ICON, ON_ICON));
    panel.on_panel_click(t0, ICON, ON_ICON);
    assert!(!panel.allow_toggle(t0 + Duration::from_secs(1), ICON, ON_ICON));
    assert!(!panel.is_open(), "the click closed the panel instead");
}

#[cfg(debug_assertions)]
#[test]
fn a_shot_panel_expires_and_leaves_embedded_mode() {
    let mut panel = TrayPanel::default();
    let now = Instant::now();
    panel.open_for_shot(
        input(unlocked(), two_drives(), true),
        now + Duration::from_secs(5),
    );
    assert!(panel.is_open() && panel.shot_input().is_some());
    let ctx = egui::Context::default();
    panel.expire_shot(&ctx, now + Duration::from_secs(1));
    assert!(panel.is_open());
    ctx.set_embed_viewports(true);
    panel.expire_shot(&ctx, now + Duration::from_secs(6));
    assert!(!panel.is_open() && panel.shot_input().is_none());
    assert!(!ctx.embed_viewports());
}

#[test]
fn the_panel_input_of_a_test_app_is_a_locked_empty_one() {
    let app = crate::app::for_tests();
    let panel = PanelInput::of(&app);
    assert_eq!(panel.vault, VaultStatus::NoVault);
    assert!(panel.drives.is_empty());
    let sync = panel
        .tiles()
        .into_iter()
        .find(|tile| tile.action == Action::SyncAll);
    assert!(sync.is_none_or(|tile| !tile.enabled));
}
