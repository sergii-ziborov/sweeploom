//! R0 shots (prefix `rewind-r0-`): the contracts commit has no bar yet, so
//! these show the seam itself: past moments on the timeline screens, the
//! Paused pill and a screen that always shows now. They need
//! `SWEEPLOOM_SHOTS_FAKE=rewind`.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::{NetView, TabKey};

/// Make sure the made-up timeline is in place and live. False skips the shot.
fn ready(app: &mut SweepLoomApp, picks: &mut TourPicks) -> bool {
    if !picks.fake.rewind {
        picks.skip = true;
        return false;
    }
    if app.rewind.is_fake() {
        crate::rewind::resume(app);
    } else {
        let fake = FakeTimeline::demo(SystemTime::now(), FakeShape::default());
        crate::rewind::inject_fake(app, &fake);
    }
    true
}

/// Pause `secs` seconds before the newest frame.
fn back(app: &mut SweepLoomApp, picks: &mut TourPicks, secs: u64) {
    if !ready(app, picks) {
        return;
    }
    let newest = crate::rewind::live(app)
        .snapshot
        .map_or_else(SystemTime::now, |snapshot| snapshot.captured_at);
    crate::rewind::seek(app, newest - Duration::from_secs(secs));
}

fn overview_live(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    ready(app, picks);
}

fn overview_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    back(app, picks, 134);
}

fn sessions_build(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    back(app, picks, 440);
}

fn flows_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    back(app, picks, 210);
    crate::top_tabs::pick(app, TabKey::Network(NetView::Flows));
}

fn settings_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    back(app, picks, 134);
}

/// Shots of the seam, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot(
            "rewind-r0-overview-live",
            Nav::Overview,
            overview_live,
            4,
            false,
        ),
        shot(
            "rewind-r0-overview-paused",
            Nav::Overview,
            overview_paused,
            4,
            false,
        ),
        shot(
            "rewind-r0-sessions-build",
            Nav::Sessions,
            sessions_build,
            4,
            false,
        ),
        shot(
            "rewind-r0-flows-paused",
            Nav::Network,
            flows_paused,
            4,
            false,
        ),
        shot(
            "rewind-r0-settings-paused",
            Nav::Settings,
            settings_paused,
            4,
            false,
        ),
        small(shot(
            "rewind-r0-compact-flows",
            Nav::Network,
            flows_paused,
            4,
            false,
        )),
        small(shot(
            "rewind-r0-compact-overview",
            Nav::Overview,
            overview_paused,
            4,
            false,
        )),
    ]
}
