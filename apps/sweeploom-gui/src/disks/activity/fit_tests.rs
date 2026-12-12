//! The Activity page at its three tiers: it fits without scrolling, the bottom row is the trailing
//! block, and the empty, unavailable and error states fit too.

use eframe::egui::{self, Pos2, Rect, Vec2, vec2};

use super::recorder::State;
use super::series::Range;
use super::state::Tab;
use super::{Metric, Mode, Pane};
use crate::app::{SweepLoomApp, for_layout_tests};
use crate::disks::DisksView;
use crate::nav::Nav;
use crate::widgets::fit::{self, PageFit, Tier};

const TIGHT: (f32, f32) = (620.0, 512.0);
const COMPACT: (f32, f32) = (880.0, 620.0);
const ROOMY: (f32, f32) = (1100.0, 772.0);

fn app() -> SweepLoomApp {
    let mut app = for_layout_tests();
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Activity;
    app
}

/// Draw the whole window three times (the layout settles) and report what the page measured.
fn measure(app: &mut SweepLoomApp, content: (f32, f32)) -> PageFit {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let window: Vec2 = vec2(content.0, content.1) + vec2(260.0, 88.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
    }
    fit::last(&ctx).unwrap_or_default()
}

fn assert_fits(app: &mut SweepLoomApp, size: (f32, f32), what: &str) -> PageFit {
    let fit = measure(app, size);
    assert!(
        !fit.fallback && fit.overflow <= 1.0,
        "{what} at {size:?}: overflow {:.1}, fallback {}",
        fit.overflow,
        fit.fallback
    );
    fit
}

#[test]
fn the_page_fits_at_620x512_880x620_and_1100x772_with_the_bottom_row_trailing() {
    for (size, tier) in [
        (TIGHT, Tier::Tight),
        (COMPACT, Tier::Compact),
        (ROOMY, Tier::Roomy),
    ] {
        let mut app = app();
        let fit = assert_fits(&mut app, size, "Activity");
        assert_eq!(fit.tier, tier, "{size:?}");
        assert!(
            fit.trailing,
            "the bottom row is the trailing block at {size:?}"
        );
        assert!(
            fit.trailing_height >= 158.0,
            "{size:?}: {}",
            fit.trailing_height
        );
    }
}

#[test]
fn every_range_pane_and_heatmap_mode_fits_at_every_size() {
    for size in [TIGHT, COMPACT, ROOMY] {
        for range in [Range::Live, Range::Day, Range::Week] {
            for (pane, tab) in [
                (Pane::Apps, Tab::Pane(Pane::Apps)),
                (Pane::Temperature, Tab::Pane(Pane::Temperature)),
                (Pane::Space, Tab::Pane(Pane::Space)),
                (Pane::Apps, Tab::Heat),
            ] {
                let mut app = app();
                let ui = &mut app.disks.activity.ui;
                (ui.range, ui.pane, ui.tight) = (range, pane, tab);
                (ui.mode, ui.metric) = (Mode::Typical, Metric::Busy);
                assert_fits(&mut app, size, &format!("{range:?}/{pane:?}/{tab:?}"));
            }
        }
    }
}

#[test]
fn one_disk_picked_and_the_zoomed_day_fit_too() {
    let mut app = app();
    let key = app.disks.activity.series[1].key.clone();
    app.disks.activity.ui.disk = Some(key);
    let end = app.disks.activity.clock() - 7_200;
    app.disks.activity.ui.zoom(end - 3600, end);
    for size in [TIGHT, ROOMY] {
        assert_fits(&mut app, size, "Disk 1, zoomed");
    }
}

#[test]
fn the_empty_unavailable_and_error_states_fit() {
    for size in [TIGHT, ROOMY] {
        let mut collecting = app();
        collecting.disks.activity.series.clear();
        assert_fits(&mut collecting, size, "Collecting");
        for state in [
            State::Unavailable,
            State::Off,
            State::Failed("It broke.".into()),
        ] {
            let mut app = app();
            app.disks.activity.status = state.clone();
            assert_fits(&mut app, size, &format!("{state:?}"));
        }
    }
}

#[test]
fn a_page_without_a_snapshot_or_volumes_still_draws() {
    let mut app = app();
    app.disks.activity.volumes.clear();
    app.disks.activity.ui.pane = Pane::Space;
    app.disks.activity.ui.tight = Tab::Pane(Pane::Space);
    assert_fits(&mut app, TIGHT, "No volumes");
}
