//! Shots of Network, Ports and Watch while rewound (package R3b).
//! They need `SWEEPLOOM_SHOTS_FAKE=rewind`.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::setup::pick;
use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::{NetView, TabKey};
use crate::watch::{Alert, WatchView, demo, demo_agents};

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

/// The newest moment of the made-up timeline.
fn newest(app: &SweepLoomApp) -> SystemTime {
    crate::rewind::live(app)
        .snapshot
        .map_or_else(SystemTime::now, |snapshot| snapshot.captured_at)
}

/// Pause `secs` seconds before the newest frame.
fn back(app: &mut SweepLoomApp, picks: &mut TourPicks, secs: u64) -> bool {
    if !ready(app, picks) {
        return false;
    }
    let at = newest(app) - Duration::from_secs(secs);
    crate::rewind::seek(app, at);
    true
}

/// The first connection to the npm registry the live history still knows.
fn npm_flow(app: &mut SweepLoomApp) {
    let found = crate::rewind::live(app)
        .flows
        .iter()
        .find(|record| record.host == "registry.npmjs.org")
        .map(|record| record.key);
    app.net.ui.selected = found;
}

fn flows(app: &mut SweepLoomApp, picks: &mut TourPicks, secs: u64) {
    if back(app, picks, secs) {
        pick(app, TabKey::Network(NetView::Flows));
        npm_flow(app);
    }
}

fn flows_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    flows(app, picks, 210);
}

/// Before npm started: the selected connection is a ghost.
fn flows_ghost(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    flows(app, picks, 270);
}

fn map_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if back(app, picks, 210) {
        pick(app, TabKey::Network(NetView::Map));
    }
}

/// Vite listened on 5173 from -5:05 to -1:00: select it at -4:00, then go to -6:00.
fn ports_ghost(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if !back(app, picks, 240) {
        return;
    }
    pick(app, TabKey::Network(NetView::Ports));
    app.net.ports = Default::default();
    crate::rewind::frame(app, ctx);
    crate::netview::ports_select_for_shot(app, ctx, 5173);
    let at = newest(app) - Duration::from_secs(360);
    crate::rewind::seek(app, at);
}

fn ports_paused(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    if !back(app, picks, 240) {
        return;
    }
    pick(app, TabKey::Network(NetView::Ports));
    app.net.ports = Default::default();
    crate::rewind::frame(app, ctx);
    crate::netview::ports_select_for_shot(app, ctx, 5173);
}

/// The fixture alerts, with the encoded-command one fired at -2:14.
fn alerts(app: &SweepLoomApp) -> Vec<Alert> {
    let at = newest(app);
    let mut all = demo::alerts(&[], &[]);
    all.extend(demo_agents::alerts(None));
    for alert in &mut all {
        let late = alert
            .card
            .as_ref()
            .is_some_and(|card| card.decoded.is_some());
        if late {
            alert.first_seen = at - Duration::from_secs(134);
            alert.last_seen = alert.first_seen;
        }
    }
    all
}

fn watch(app: &mut SweepLoomApp, picks: &mut TourPicks, secs: Option<u64>) -> bool {
    let ok = match secs {
        Some(secs) => back(app, picks, secs),
        None => ready(app, picks),
    };
    if !ok || crate::edition::STORE {
        picks.skip = true;
        return false;
    }
    pick(app, TabKey::Watch(WatchView::Alerts));
    app.prefs.watch_agents = crate::prefs::AgentMode::Show;
    let all = alerts(app);
    app.watch.inject_fake(all);
    true
}

/// At -3:00 the -2:14 alert is a "newer alert"; a High alert of the list is open.
fn watch_paused(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !watch(app, picks, Some(180)) {
        return;
    }
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.rule.id == "file.browser_secrets")
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

/// The selected alert is the one that fired after the moment shown.
fn watch_late(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !watch(app, picks, Some(180)) {
        return;
    }
    let id = (app.watch.alerts().iter())
        .find(|alert| {
            alert
                .card
                .as_ref()
                .is_some_and(|card| card.decoded.is_some())
        })
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

/// Live, with the decoded command in the detail: the buttons must not overlap it.
fn watch_decoded(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !watch(app, picks, None) {
        return;
    }
    let id = (app.watch.alerts().iter())
        .find(|alert| {
            alert
                .card
                .as_ref()
                .is_some_and(|card| card.decoded.is_some())
        })
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    let net = Nav::Network;
    let alerts = Nav::Watch;
    vec![
        shot("rewind-flows-paused", net, flows_paused, 3, true),
        shot("rewind-flows-ghost", net, flows_ghost, 3, true),
        shot("rewind-map-paused", net, map_paused, 3, true),
        small(shot("rewind-flows-paused-880", net, flows_paused, 3, true)),
        shot("rewind-ports-ghost", net, ports_ghost, 3, false),
        shot("rewind-ports-paused", net, ports_paused, 3, false),
        small(shot("rewind-ports-ghost-880", net, ports_ghost, 3, false)),
        small(shot("rewind-ports-paused-880", net, ports_paused, 3, false)),
        shot("rewind-watch-paused", alerts, watch_paused, 3, false),
        shot("rewind-watch-late", alerts, watch_late, 3, false),
        shot("rewind-watch-decoded", alerts, watch_decoded, 3, false),
        small(shot(
            "rewind-watch-paused-880",
            alerts,
            watch_paused,
            3,
            false,
        )),
        small(shot(
            "rewind-watch-decoded-880",
            alerts,
            watch_decoded,
            3,
            false,
        )),
    ]
}
