//! Shots of Disks › Activity (D4). They need `SWEEPLOOM_SHOTS_FAKE=activity`
//! (`Activity::fake`; add `disks` for the drive letters and temperature limits of the fake machine)
//! and set `picks.skip` without it, except `disks-activity-store`, which runs on real counters.

use eframe::egui;

use super::setup::pick;
use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::disks::activity::{Activity, Metric, Mode, Pane, Range, Tab};
use crate::disks::{DisksScreen, DisksView};
use crate::nav::Nav;
use crate::top_tabs::TabKey;

/// Show `view` of Disks on the fake history. False (and the shot skipped) without the fake token.
fn open(app: &mut SweepLoomApp, picks: &mut TourPicks, view: DisksView) -> bool {
    pick(app, TabKey::Disks(view));
    if !picks.fake.activity {
        picks.skip = true;
        return false;
    }
    if picks.fake.disks {
        app.disks = DisksScreen::fake();
    } else {
        app.disks.activity = Activity::fake();
    }
    app.disks.view = view;
    true
}

fn activity(app: &mut SweepLoomApp, picks: &mut TourPicks) -> bool {
    open(app, picks, DisksView::Activity)
}

fn live(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range, ui.pane) = (None, Range::Live, Pane::Apps);
    }
}

fn day(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let key = app.disks.activity.series_keys().get(1).cloned();
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range, ui.metric) = (key, Range::Day, Metric::Bytes);
    }
}

fn week(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range) = (None, Range::Week);
        (ui.mode, ui.metric) = (Mode::Typical, Metric::Busy);
    }
}

fn temperature(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let key = app.disks.activity.series_keys().first().cloned();
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range, ui.pane) = (key, Range::Day, Pane::Temperature);
    }
}

fn space(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.pane, ui.volume) = (None, Pane::Space, Some("C:\\".to_owned()));
    }
}

fn min(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range, ui.tight) = (None, Range::Live, Tab::Pane(Pane::Apps));
    }
}

fn min_heat(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        let ui = &mut app.disks.activity.ui;
        (ui.disk, ui.range, ui.tight) = (None, Range::Live, Tab::Heat);
    }
}

/// The first second: the recorder has not produced a point yet.
fn empty(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if activity(app, picks) {
        app.disks.activity.clear_for_shot();
    }
}

/// Real counters: the tab as the Mac App Store edition shows it (bytes only), or the normal one.
fn store(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    pick(app, TabKey::Disks(DisksView::Activity));
}

/// The Drives tab with the 64 x 18 sparks on its cards (they come with the Drives cards, D3).
fn drives_spark(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, DisksView::Drives);
}

/// Activity shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let disks = Nav::Disks;
    vec![
        shot("disks-activity", disks, live, 2, false),
        shot("disks-activity-day", disks, day, 2, false),
        shot("disks-activity-week", disks, week, 2, false),
        shot("disks-activity-temp", disks, temperature, 2, false),
        shot("disks-activity-space", disks, space, 2, false),
        sized(
            shot("disks-activity-min", disks, min, 2, false),
            880.0,
            600.0,
        ),
        sized(
            shot("disks-activity-min-heat", disks, min_heat, 2, false),
            880.0,
            600.0,
        ),
        shot("disks-activity-empty", disks, empty, 1, false),
        shot("disks-activity-store", disks, store, 3, true),
        shot("disks-drives-spark", disks, drives_spark, 2, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_the_ten_activity_shots_and_only_one_is_taken_in_the_store_edition() {
        let list = list();
        assert_eq!(list.len(), 10);
        let store: Vec<_> = list.iter().filter(|s| s.store).map(|s| s.name).collect();
        assert_eq!(store, ["disks-activity-store"]);
        let small: Vec<_> = list
            .iter()
            .filter(|s| s.size.is_some())
            .map(|s| s.name)
            .collect();
        assert_eq!(small, ["disks-activity-min", "disks-activity-min-heat"]);
        assert!(list.iter().all(|s| s.nav == Nav::Disks));
    }

    #[test]
    fn without_the_token_a_fake_shot_is_skipped_and_with_it_the_history_loads() {
        let mut app = crate::app::for_tests();
        let ctx = egui::Context::default();
        let mut picks = TourPicks::default();
        live(&mut app, &ctx, &mut picks);
        assert!(picks.skip);
        let mut picks = TourPicks::default();
        picks.fake.activity = true;
        app.disks.activity = Activity::new();
        week(&mut app, &ctx, &mut picks);
        assert!(!picks.skip);
        assert_eq!(app.disks.activity.series_keys().len(), 2);
        assert_eq!(app.disks.activity.ui.range, Range::Week);
        assert_eq!(app.disks.view, DisksView::Activity);
        empty(&mut app, &ctx, &mut picks);
        assert!(app.disks.activity.series_keys().is_empty());
        let mut picks = TourPicks::default();
        picks.fake.activity = true;
        picks.fake.disks = true;
        space(&mut app, &ctx, &mut picks);
        assert_eq!(app.disks.activity.ui.pane, Pane::Space);
        assert!(app.disks.data.snapshot().is_some(), "the fake machine");
    }
}
