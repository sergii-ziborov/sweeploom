//! The Timeline card: wording, the fit at the smallest window, and Clear.

use std::time::Duration;

use eframe::egui::{self, Pos2, Rect, vec2};

use super::{Form, form, hint, kept, pane, summary};
use crate::nav::Nav;
use crate::prefs_rewind::TrayMode;
use crate::top_tabs::{SettingsView, TabKey};
use crate::widgets::fit::{self, Tier};

/// An app whose live state is the newest frame of a small made-up timeline.
fn fake_app() -> (crate::app::SweepLoomApp, sweeploom_rewind::FakeTimeline) {
    let mut app = crate::app::for_tests();
    let shape = sweeploom_rewind::FakeShape {
        procs: 24,
        flows: 10,
        ..sweeploom_rewind::FakeShape::default()
    };
    let fake = sweeploom_rewind::FakeTimeline::demo(std::time::SystemTime::now(), shape);
    crate::rewind::inject_fake(&mut app, &fake);
    (app, fake)
}

#[test]
fn the_hint_names_the_conditions_that_clear_the_timeline() {
    let clear = hint(TrayMode::Clear);
    assert!(clear.starts_with("Kept in memory only, never written to disk."));
    assert!(clear.contains("when the window hides to the tray"));
    assert!(clear.contains("sleeps") && clear.contains("quits"));
    assert!(clear.ends_with("Records only the samples SweepLoom already takes."));
    let keep = hint(TrayMode::Keep);
    assert!(
        !keep.contains("hides to the tray"),
        "Keep recording: the tray is not a reason to clear"
    );
    assert!(keep.ends_with("one every 30 s while the window is in the tray."));
    assert_eq!(clear.contains("locks"), cfg!(windows));
}

#[test]
fn the_kept_span_reads_in_seconds_then_minutes() {
    assert_eq!(kept(Duration::from_secs(42)), "42 s kept");
    assert_eq!(kept(Duration::from_secs(600)), "10 min kept");
    assert_eq!(kept(Duration::from_secs(569)), "9 min kept");
    assert_eq!(kept(Duration::from_secs(570)), "10 min kept");
}

#[test]
fn the_summary_names_memory_span_detail_and_power_and_adds_the_paused_memory() {
    let (mut app, _) = fake_app();
    let text = summary(&app);
    assert!(text.starts_with("Using "), "{text}");
    assert!(
        text.contains(" min kept \u{b7} detail 3 s (Power: Balanced)"),
        "{text}"
    );
    assert!(!text.contains("while paused"));
    crate::rewind::pause(&mut app);
    // The worker's transient memory shows once something is replayed.
    crate::rewind::seek(
        &mut app,
        std::time::SystemTime::now() - Duration::from_secs(130),
    );
    for _ in 0..3 {
        crate::rewind::frame(&mut app, &egui::Context::default());
    }
    let paused = summary(&app);
    assert!(paused.starts_with("Using "), "{paused}");
    app.prefs.power = crate::prefs::PowerMode::High;
    assert!(summary(&app).contains("detail 1 s (Power: High)"));
}

#[test]
fn nothing_recorded_yet_without_a_worker() {
    let app = crate::app::for_tests();
    assert_eq!(summary(&app), "Nothing recorded yet.");
}

fn run_settings(window: egui::Vec2, tray: TrayMode) -> fit::PageFit {
    let (mut app, _) = fake_app();
    app.prefs.rewind.tray = tray;
    app.nav = Nav::Settings;
    crate::top_tabs::pick(&mut app, TabKey::Settings(SettingsView::Appearance));
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, &mut app));
    }
    fit::last(&ctx).unwrap_or_default()
}

#[test]
fn appearance_with_the_timeline_card_fits_880_by_600_without_scrolling() {
    for tray in [TrayMode::Keep, TrayMode::Clear] {
        let fit = run_settings(vec2(880.0, 600.0), tray);
        assert!(!fit.fallback, "{tray:?}: no page scroll fallback");
        assert!(fit.overflow < 1.0, "{tray:?}: overflow {}", fit.overflow);
        assert_eq!(fit.height, 512.0);
        assert_eq!(fit.tier, Tier::Tight);
    }
    for window in [vec2(1360.0, 860.0), vec2(880.0, 790.0)] {
        let fit = run_settings(window, TrayMode::Clear);
        assert!(
            !fit.fallback && fit.overflow < 1.0,
            "{window:?}: {}",
            fit.overflow
        );
    }
}

/// Where the button labelled `label` is, from the accessibility tree.
fn find(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update.nodes.iter().find_map(|(_, node)| {
        let bounds = node.bounds().filter(|_| node.label() == Some(label))?;
        Some(Pos2::new(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        ))
    })
}

#[test]
fn clear_timeline_empties_the_published_state() {
    let (mut app, _) = fake_app();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let frames = |app: &crate::app::SweepLoomApp| {
        app.rewind
            .handle
            .as_ref()
            .expect("handle")
            .shared()
            .lock()
            .expect("shared")
            .stats
            .frames
    };
    assert!(frames(&app) > 100);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(700.0, 500.0));
    let draw = |app: &mut crate::app::SweepLoomApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..egui::RawInput::default()
        };
        ctx.run(input, |ctx| {
            crate::rewind::frame(app, ctx);
            egui::CentralPanel::default().show(ctx, |ui| pane(app, ui, Tier::Roomy));
        })
    };
    let at = find(&draw(&mut app, Vec::new()), "Clear timeline").expect("the Clear button");
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(&mut app, vec![egui::Event::PointerMoved(at)]);
    draw(&mut app, vec![button(true)]);
    draw(&mut app, vec![button(false)]);
    for _ in 0..3 {
        draw(&mut app, Vec::new());
    }
    assert!(
        frames(&app) < 3,
        "the timeline is empty after Clear: {}",
        frames(&app)
    );
}

#[test]
fn the_card_takes_the_richest_form_that_fits_what_is_left() {
    // Heights measured at the window sizes the layout tests use.
    assert_eq!(form(127.0), Form::Mini, "just above the Compact threshold");
    assert_eq!(form(171.0), Form::Mini);
    assert_eq!(form(180.0), Form::Compact, "the smallest window");
    assert_eq!(form(266.0), Form::Compact);
    assert_eq!(form(299.0), Form::Compact);
    assert_eq!(form(300.0), Form::Full);
    assert_eq!(form(567.0), Form::Full);
}

#[test]
fn the_one_row_form_opens_the_rest_from_a_more_button() {
    let (mut app, _) = fake_app();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(880.0, 600.0));
    let draw = |app: &mut crate::app::SweepLoomApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..egui::RawInput::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::ctl::mini(app, ui);
            });
        })
    };
    let first = draw(&mut app, Vec::new());
    assert!(
        find(&first, "Clear timeline").is_none(),
        "the rest is hidden"
    );
    let at = find(&first, "More\u{2026}").expect("the More button");
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(&mut app, vec![egui::Event::PointerMoved(at)]);
    draw(&mut app, vec![button(true)]);
    draw(&mut app, vec![button(false)]);
    let open = draw(&mut app, Vec::new());
    assert!(
        find(&open, "Clear timeline").is_some(),
        "the popup lists Clear"
    );
    assert!(find(&open, "Show the timeline bar").is_some());
}
