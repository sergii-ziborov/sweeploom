//! Strip modes, hysteresis, reserved badge widths and headless rendering.

use super::fit::{Fit, FitState, TabW, TabWidths, fit};
use super::*;
use crate::nav::Nav;

/// Fixture: 7 px per label character; a count pill is 40 px, a size pill 68 px.
fn widths(tabs: &[(&str, Option<BadgeKind>)], selected: usize) -> TabWidths {
    TabWidths {
        tabs: tabs
            .iter()
            .map(|(label, badge)| TabW {
                label: label.len() as f32 * 7.0,
                badge: match badge {
                    None => 0.0,
                    Some(BadgeKind::Size) => 68.0,
                    Some(_) => 40.0,
                },
            })
            .collect(),
        selected,
    }
}

fn cleanup() -> TabWidths {
    let size = Some(BadgeKind::Size);
    widths(
        &[
            ("Output", size),
            ("Projects", None),
            ("Docker", size),
            ("Xcode", size),
            ("Packages", size),
            ("Caches", size),
            ("AI models", size),
            ("Archives", size),
            ("Explorer", None),
        ],
        0,
    )
}

fn sessions() -> TabWidths {
    let count = Some(BadgeKind::Count);
    widths(
        &[
            ("Dev sessions", count),
            ("All apps", count),
            ("Process tree", count),
        ],
        0,
    )
}

fn network() -> TabWidths {
    let count = Some(BadgeKind::Count);
    widths(
        &[
            ("Processes", count),
            ("Flows", count),
            ("Map", None),
            ("Ports", count),
        ],
        0,
    )
}

fn mode(widths: &TabWidths, window: f32) -> Fit {
    fit(widths, window - 416.0, None, 0.0, 1).mode
}

#[test]
fn modes_follow_the_window_width_table() {
    let rows = [
        (1360.0, Fit::SelectedBadge, Fit::Full, Fit::Full),
        (1280.0, Fit::SelectedBadge, Fit::Full, Fit::Full),
        (1230.0, Fit::NoBadges, Fit::Full, Fit::Full),
        (
            880.0,
            Fit::IconsOnly,
            Fit::SelectedBadge,
            // "Ports" is shorter than the old "Listening" tab.
            Fit::Full,
        ),
    ];
    for (window, cleanup_mode, sessions_mode, network_mode) in rows {
        assert_eq!(mode(&cleanup(), window), cleanup_mode, "cleanup {window}");
        assert_eq!(
            mode(&sessions(), window),
            sessions_mode,
            "sessions {window}"
        );
        assert_eq!(mode(&network(), window), network_mode, "network {window}");
    }
}

#[test]
fn a_very_narrow_strip_overflows_the_trailing_tabs() {
    let widths = cleanup();
    let state = fit(&widths, 300.0, None, 0.0, 1);
    let Fit::Overflow(n) = state.mode else {
        panic!("expected overflow, got {:?}", state.mode);
    };
    assert!(n >= 1 && widths.required(state.mode) <= 300.0);
    let hidden = widths.hidden(state.mode);
    assert_eq!(hidden.len(), n);
    assert!(!hidden.contains(&widths.selected));
    assert!(hidden.contains(&8), "the last tab goes first");
}

#[test]
fn tighter_applies_at_once_roomier_waits_two_seconds_and_24_px() {
    let widths = cleanup();
    let held = fit(&widths, 814.0, None, 0.0, 1);
    assert_eq!(held.mode, Fit::NoBadges);
    // Roomy but too soon.
    assert_eq!(fit(&widths, 944.0, Some(held), 0.5, 1).mode, Fit::NoBadges);
    // Roomy and held long enough, with 24 px to spare (862 + 24 = 886).
    assert_eq!(
        fit(&widths, 944.0, Some(held), 2.1, 1).mode,
        Fit::SelectedBadge
    );
    // Fits, but without the 24 px of spare room.
    assert_eq!(fit(&widths, 870.0, Some(held), 5.0, 1).mode, Fit::NoBadges);
    // Tighter is immediate.
    let roomy = FitState {
        mode: Fit::SelectedBadge,
        since: 10.0,
        sig: 1,
    };
    assert_eq!(
        fit(&widths, 800.0, Some(roomy), 10.1, 1).mode,
        Fit::NoBadges
    );
}

#[test]
fn a_width_that_wobbles_does_not_flip_flop() {
    let widths = cleanup();
    let mut state = fit(&widths, 860.0, None, 0.0, 1);
    let mut changes = 0;
    for step in 1..=19 {
        let available = if step % 2 == 0 { 850.0 } else { 880.0 };
        let next = fit(&widths, available, Some(state), f64::from(step) * 0.1, 1);
        changes += usize::from(next.mode != state.mode);
        state = next;
    }
    assert!(changes <= 1, "{changes} flips in 2 s");
}

#[test]
fn a_different_tab_set_restarts_the_hold() {
    let widths = cleanup();
    let held = fit(&widths, 814.0, None, 0.0, 1);
    assert_eq!(
        fit(&widths, 944.0, Some(held), 0.2, 2).mode,
        Fit::SelectedBadge
    );
}

#[test]
fn badge_growth_never_moves_the_tabs() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let painter = ui.painter().clone();
            let badge = |text: &str, kind| Badge {
                text: text.to_owned(),
                kind,
            };
            let same = |a: &str, b: &str, kind| {
                let (a, b) = (badge(a, kind), badge(b, kind));
                assert_eq!(pill_width(&painter, &a), pill_width(&painter, &b), "{a:?}");
            };
            same("99", "100", BadgeKind::Count);
            same("999", "1000", BadgeKind::Count);
            same("2.0 GB", "999.9 GB", BadgeKind::Size);
            same("1 stale", "99 stale", BadgeKind::Warn);
            let wide = badge("123456", BadgeKind::Count);
            assert!(
                pill_width(&painter, &wide) > pill_width(&painter, &badge("1", BadgeKind::Count))
            );
        });
    });
}

fn render(app: &SweepLoomApp, available: f32, open_menu: bool) -> Option<TabKey> {
    let header = crate::top_tabs::declare(app);
    let ctx = egui::Context::default();
    let mut picked = None;
    for frame in 0..3 {
        let input = egui::RawInput {
            time: Some(f64::from(frame) * 0.1),
            ..Default::default()
        };
        if open_menu && frame == 1 {
            egui::Popup::open_id(&ctx, overflow_popup_id());
        }
        let _ = ctx.run(input, |ctx| {
            egui::TopBottomPanel::top("test-header").show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if header.tabs.is_empty() {
                        title(ui, &header);
                    } else {
                        picked = strip(ui, &header, available).or(picked);
                    }
                    help_mark(ui, &header.help);
                });
            });
        });
    }
    picked
}

#[test]
fn the_strip_renders_headless_for_every_screen() {
    for nav in crate::nav::Nav::ALL {
        let mut app = crate::app::for_tests();
        app.nav = nav;
        for available in [900.0, 464.0, 200.0] {
            assert_eq!(render(&app, available, false), None, "{nav:?} {available}");
        }
    }
    let mut app = crate::app::for_tests();
    app.nav = Nav::Cleanup;
    assert_eq!(render(&app, 200.0, true), None);
}

#[test]
fn the_six_settings_tabs_never_fold_into_a_menu_at_the_minimum_window() {
    let mut app = crate::app::for_tests();
    app.nav = Nav::Settings;
    let header = crate::top_tabs::declare(&app);
    assert_eq!(header.tabs.len(), if crate::edition::STORE { 5 } else { 6 });
    let tabs: Vec<TabW> = header
        .tabs
        .iter()
        .map(|tab| TabW {
            label: tab.label.len() as f32 * 7.0,
            badge: 0.0,
        })
        .collect();
    for selected in 0..header.tabs.len() {
        let widths = TabWidths {
            tabs: Vec::clone(&tabs),
            selected,
        };
        let chosen = mode(&widths, 880.0);
        assert!(
            !matches!(chosen, Fit::Overflow(_)),
            "selected {selected}: {chosen:?}"
        );
    }
}
