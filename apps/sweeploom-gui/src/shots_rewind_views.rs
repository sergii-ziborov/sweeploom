//! Shots of Overview, Sessions, History and the Inspector while rewound (package R3a, prefix `r3a-`).
//! They need `SWEEPLOOM_SHOTS_FAKE=rewind`, and a default-features debug build.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Nav;

/// Pause `secs` seconds before the newest frame of the made-up timeline and
/// take the answer, so the setup can look things up in the moment shown.
fn back(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks, secs: u64) -> bool {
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
    let newest = crate::rewind::live(app)
        .snapshot
        .map_or_else(SystemTime::now, |snapshot| snapshot.captured_at);
    crate::rewind::seek(app, newest - Duration::from_secs(secs));
    crate::rewind::frame(app, ctx);
    true
}

fn key_of(app: &SweepLoomApp, pid: u32) -> Option<ProcessKey> {
    let found = app
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.processes.iter().find(|p| p.pid == pid));
    found.map(|process| process.key)
}

fn sessions_build(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if !back(app, ctx, picks, 440) {
        return;
    }
    app.selected_session = app
        .sessions
        .iter()
        .find(|session| session.processes.iter().any(|key| key.pid == 9000))
        .map(|session| session.id);
}

fn history_paused(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if back(app, ctx, picks, 200) {
        app.history_view = crate::screens::HistoryView::Activity;
    }
}

fn overview_paused(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    back(app, ctx, picks, 134);
}

/// The Inspector on a vite process that ran at the moment shown and is gone now.
fn inspector_shown(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if back(app, ctx, picks, 200)
        && let Some(key) = key_of(app, 9200)
    {
        app.inspect
            .open(Subject::Process(key), InspectTab::Overview, None);
    }
}

/// The Inspector on a process that was not running yet at the moment shown.
fn inspector_absent(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if !back(app, ctx, picks, 200) {
        return;
    }
    let live = crate::rewind::live(app).snapshot;
    let key = live
        .and_then(|snapshot| snapshot.processes.iter().find(|p| p.pid == 9600))
        .map(|process| process.key);
    if let Some(key) = key {
        app.inspect
            .open(Subject::Process(key), InspectTab::Overview, None);
    }
}

/// The Inspector on the whole vite session at the moment shown: members, with
/// the helper checkboxes locked.
fn inspector_session(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if !back(app, ctx, picks, 200) {
        return;
    }
    let id = app
        .sessions
        .iter()
        .find(|session| session.processes.iter().any(|key| key.pid == 9200))
        .map(|session| session.id);
    if let Some(id) = id {
        app.inspect
            .open(Subject::Session(id), InspectTab::Overview, None);
    }
}
/// Shots of this package, in tour order. They are listed for the App Store
/// edition too (the table test ties that flag to the names), and skip themselves
/// without the made-up timeline.
pub(super) fn list() -> Vec<ShotSpec> {
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot("r3a-sessions-build", Nav::Sessions, sessions_build, 4, true),
        shot("r3a-history-paused", Nav::History, history_paused, 4, true),
        shot(
            "r3a-overview-paused",
            Nav::Overview,
            overview_paused,
            4,
            true,
        ),
        shot(
            "r3a-inspector-shown",
            Nav::Sessions,
            inspector_shown,
            4,
            true,
        ),
        shot(
            "r3a-inspector-absent",
            Nav::Sessions,
            inspector_absent,
            4,
            true,
        ),
        shot(
            "r3a-inspector-session",
            Nav::Sessions,
            inspector_session,
            4,
            true,
        ),
        small(shot(
            "r3a-compact-sessions",
            Nav::Sessions,
            sessions_build,
            4,
            true,
        )),
        small(shot(
            "r3a-compact-inspector",
            Nav::Sessions,
            inspector_absent,
            4,
            true,
        )),
    ]
}
