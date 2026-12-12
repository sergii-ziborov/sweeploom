//! Shots of Watch 2 (`SWEEPLOOM_SHOTS_FAKE=watch`, C.3 of the spec). Every name starts with
//! `watch-`, so the App Store edition leaves them out. The fixtures are `watch::demo_w2`.

use eframe::egui;

use super::{ShotSpec, TourPicks, seed, select, shot, sized, view};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::watch::WatchView;

/// Open the alert whose target ends with `suffix` (`#frames`, `#twin`).
fn select_target(app: &mut SweepLoomApp, suffix: &str) {
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.target.ends_with(suffix))
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn alerts(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
}

fn spike(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select(app, "app.spike");
}

fn trend(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select(app, "app.trend");
}

fn usb(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select(app, "app.usb_exec");
}

fn wifi(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select_target(app, "#frames");
}

fn twin(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select_target(app, "#twin");
}

fn rules(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Rules);
    app.watch.show_rule("app.spike");
}

/// The Wi-Fi toast over Overview.
fn toast(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    app.nav = Nav::Overview;
    seed(app, picks);
    app.watch.fake_fresh();
}

/// Watch 2 shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let watch = Nav::Watch;
    vec![
        shot("watch-w2-alerts", watch, alerts, 2, false),
        shot("watch-w2-spike", watch, spike, 2, false),
        shot("watch-w2-trend", watch, trend, 2, false),
        shot("watch-w2-usb", watch, usb, 2, false),
        shot("watch-w2-wifi", watch, wifi, 2, false),
        shot("watch-w2-wifi-twin", watch, twin, 2, false),
        shot("watch-w2-rules", watch, rules, 1, false),
        shot("watch-w2-toast", Nav::Overview, toast, 2, false),
        sized(
            shot("watch-w2-wifi-880", watch, wifi, 2, false),
            880.0,
            600.0,
        ),
    ]
}
