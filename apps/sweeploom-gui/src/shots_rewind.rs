//! Shots of the timeline bar, pill, keys and Settings pane (package R2).
//! They need `SWEEPLOOM_SHOTS_FAKE=rewind`: a made-up ten minutes stands in
//! for the live samples, so a shot never shows a real timeline.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::PendingTermination;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::{NetView, SettingsView, TabKey};

/// Seconds a shot settles. The made-up "now" is this far ahead, so the age the
/// pill shows when the picture is taken is the one the setup asked for.
const SETTLE: u64 = 2;

/// Put a fresh made-up timeline in place, live. `None` skips the shot.
fn ready(
    app: &mut SweepLoomApp,
    ctx: &egui::Context,
    picks: &mut TourPicks,
) -> Option<FakeTimeline> {
    if !picks.fake.rewind {
        picks.skip = true;
        return None;
    }
    crate::rewind::resume(app);
    app.timeline_force_hover(ctx, None);
    let now = SystemTime::now() + Duration::from_secs(SETTLE);
    let fake = FakeTimeline::demo(now, FakeShape::default());
    crate::rewind::inject_fake(app, &fake);
    Some(fake)
}

/// Pause `secs` seconds before the newest frame.
fn back(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks, secs: u64) {
    if let Some(fake) = ready(app, ctx, picks) {
        crate::rewind::seek(app, fake.ago(secs));
    }
}

fn overview_live(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    ready(app, ctx, picks);
}

/// The scrubber on the Medium alert's diamond.
fn overview_paused(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    back(app, ctx, picks, 134);
}

/// Inside the "Not recorded" span: the scrubber lands on its edge.
fn gap(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    back(app, ctx, picks, 540);
}

/// Hover over the Medium alert's bin on Network, Map, live.
fn hover(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if ready(app, ctx, picks).is_some() {
        crate::top_tabs::pick(app, TabKey::Network(NetView::Map));
        app.timeline_force_hover(ctx, Some(1.0 - 134.0 / 600.0));
    }
}

/// The window sat in the tray from -6:40 to -6:00 (the band), hover inside it.
fn tray(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if let Some(fake) = ready(app, ctx, picks) {
        app.timeline_mark_tray((fake.ago(400), fake.ago(360)));
        app.timeline_force_hover(ctx, Some(1.0 - 380.0 / 600.0));
    }
}

/// Terminate clicked while paused: back to live, then the usual confirmation
/// on the live session (the claude session runs now).
fn stop_guard(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    let Some(fake) = ready(app, ctx, picks) else {
        return;
    };
    crate::rewind::seek(app, fake.ago(134));
    let id = crate::rewind::live(app)
        .sessions
        .iter()
        .find(|session| session.processes.iter().any(|key| key.pid == 9500))
        .map(|session| session.id);
    app.selected_session = id;
    crate::rewind::resume(app);
    let live = id
        .and_then(|id| crate::rewind::live_session(app, id))
        .cloned();
    if let Some(live) = live {
        let root = live.processes.first().copied();
        app.pending_stop = root.and_then(|root| PendingTermination::freeze(root, &live.processes));
        app.confirm_terminate = app.pending_stop.is_some();
    }
}

fn settings(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if ready(app, ctx, picks).is_some() {
        crate::top_tabs::pick(app, TabKey::Settings(SettingsView::Appearance));
    }
}

/// Flows at -2:14 in a narrow window: the short readout, "Back to live" and the chip.
fn compact(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    back(app, ctx, picks, 134);
    crate::top_tabs::pick(app, TabKey::Network(NetView::Flows));
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot(
            "rewind-overview-live",
            Nav::Overview,
            overview_live,
            SETTLE,
            true,
        ),
        shot(
            "rewind-overview-paused",
            Nav::Overview,
            overview_paused,
            SETTLE,
            true,
        ),
        shot("rewind-hover", Nav::Network, hover, SETTLE, true),
        shot("rewind-gap", Nav::Overview, gap, SETTLE, true),
        shot("rewind-tray", Nav::Overview, tray, SETTLE, true),
        shot("rewind-stop-guard", Nav::Sessions, stop_guard, SETTLE, true),
        small(shot(
            "rewind-settings",
            Nav::Settings,
            settings,
            SETTLE,
            true,
        )),
        small(shot("rewind-compact", Nav::Network, compact, SETTLE, true)),
    ]
}
