//! The page keeps its height with the bar on (spec 4.2), and the bar's
//! controls fit its 24 px (spec 4.3).

use eframe::egui::{self, Pos2, Rect, Vec2, vec2};
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::lay::{Layout, layout};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::rewind::{self, BAR_H, bar_visible, inject_fake, timeline_screen};
use crate::top_tabs::{self, TabKey};
use crate::widgets::fit::{self, PageFit};

fn app_with_bar() -> SweepLoomApp {
    let mut app = crate::chrome::layout_fixtures::busy_app(14);
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    inject_fake(
        &mut app,
        &FakeTimeline::demo(std::time::SystemTime::now(), shape),
    );
    app
}

/// Draw the whole window and report what the page measured.
fn measure(app: &mut SweepLoomApp, window: Vec2) -> PageFit {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
    }
    fit::last(&ctx).unwrap_or_default()
}

/// Every timeline screen with each of its header tabs.
fn timeline_screens(app: &mut SweepLoomApp) -> Vec<(Nav, Option<TabKey>)> {
    let mut out = Vec::new();
    for nav in Nav::ALL.into_iter().filter(|nav| nav.visible()) {
        app.nav = nav;
        let tabs = top_tabs::declare(app).tabs;
        let keys: Vec<Option<TabKey>> = if tabs.is_empty() {
            vec![None]
        } else {
            tabs.iter().map(|tab| Some(tab.key)).collect()
        };
        for key in keys {
            if let Some(key) = key {
                top_tabs::pick(app, key);
            }
            if timeline_screen(app) {
                out.push((nav, key));
            }
        }
    }
    out
}

fn open(app: &mut SweepLoomApp, (nav, key): (Nav, Option<TabKey>)) {
    app.nav = nav;
    if let Some(key) = key {
        top_tabs::pick(app, key);
    }
}

#[test]
fn every_timeline_screen_keeps_its_page_height_with_the_bar_on() {
    let mut app = app_with_bar();
    let screens = timeline_screens(&mut app);
    assert!(
        screens.len() >= 9,
        "Overview, Sessions, History, Network, Watch, Browser: {screens:?}"
    );
    for screen in screens {
        for window in [vec2(880.0, 600.0), vec2(1360.0, 860.0), vec2(880.0, 790.0)] {
            open(&mut app, screen);
            app.prefs.rewind.show_bar = true;
            assert!(bar_visible(&app), "{screen:?}: the bar shows");
            let on = measure(&mut app, window);
            app.prefs.rewind.show_bar = false;
            assert!(!bar_visible(&app));
            let off = measure(&mut app, window);
            assert_eq!(on.height, off.height, "{screen:?} at {window:?}");
            assert_eq!(on.tier, off.tier, "{screen:?} at {window:?}");
            assert_eq!(on.fallback, off.fallback, "{screen:?} at {window:?}");
            if window == vec2(880.0, 600.0) {
                assert_eq!(on.height, 512.0, "{screen:?}");
                assert!(!on.fallback, "{screen:?}");
            }
        }
    }
}

#[test]
fn the_page_does_not_move_when_the_timeline_is_paused() {
    let mut app = app_with_bar();
    open(&mut app, (Nav::Network, None));
    let live = measure(&mut app, vec2(880.0, 600.0));
    rewind::pause(&mut app);
    let paused = measure(&mut app, vec2(880.0, 600.0));
    assert_eq!(
        (live.height, live.fallback),
        (paused.height, paused.fallback)
    );
    assert_eq!(paused.height, 512.0);
}

/// Widths of "Back to live" and of the readout at 12 pt as the bar measures them.
fn widths(wide: bool) -> (f32, f32) {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let mut out = (0.0, 0.0);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let live = super::buttons::live_width(ui);
            let text = super::lay::readout_text(
                std::time::SystemTime::now() - std::time::Duration::from_secs(134),
                wide,
            );
            let galley = ui.painter().layout_no_wrap(
                text,
                egui::FontId::monospace(12.0),
                egui::Color32::WHITE,
            );
            out = (live, galley.size().x);
        });
    });
    out
}

fn inside(bar: Rect, rect: Rect) -> bool {
    bar.contains_rect(rect)
}

fn assert_fits(lay: &Layout, bar: Rect, readout_text_w: f32, label: &str) {
    let live = lay.live.expect("Back to live while rewound");
    let readout = lay.readout.expect("readout while rewound");
    for (name, rect) in [
        ("step back", lay.left[0]),
        ("pause", lay.left[1]),
        ("step forward", lay.left[2]),
        ("track", lay.track),
        ("readout", readout),
        ("Back to live", live),
        ("chip", lay.chip),
    ] {
        assert!(
            inside(bar, rect),
            "{label}: {name} {rect:?} is outside {bar:?}"
        );
    }
    assert!(lay.left[2].right() <= lay.track.left(), "{label}");
    assert!(lay.track.right() <= readout.left(), "{label}");
    assert!(readout.right() <= live.left(), "{label}");
    assert!(live.right() <= lay.chip.left(), "{label}");
    assert!(
        readout_text_w <= readout.width(),
        "{label}: the readout is clipped"
    );
    assert!(lay.track.height() >= 20.0 && lay.chip.height() <= BAR_H);
}

#[test]
fn the_rewound_right_group_fits_the_bar_at_880_and_1360() {
    for (page, wide) in [(620.0, false), (1100.0, true)] {
        let (live_w, text_w) = widths(wide);
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(page, BAR_H));
        let floor: f32 = if wide { 112.0 } else { 52.0 };
        let readout_w = floor.max(text_w.ceil() + 2.0);
        let lay = layout(bar, true, (live_w, readout_w));
        assert_fits(&lay, bar, text_w, &format!("page {page}"));
        assert!(
            live_w > 70.0 && live_w < 110.0,
            "Back to live is about 90 px: {live_w}"
        );
        // The spec's track: 330 px at 880 (page 620), 750 at 1360 (page 1,100).
        let want = if wide { 750.0 } else { 330.0 };
        assert!(
            (lay.track.width() - want).abs() <= 16.0,
            "{}",
            lay.track.width()
        );
        let live = layout(bar, false, (live_w, readout_w));
        assert!(live.readout.is_none() && live.live.is_none());
        assert!(live.track.width() > lay.track.width());
    }
}
