//! Shots of the Ports tab on the demo machine. They need
//! `SWEEPLOOM_SHOTS_FAKE=ports`: the listeners and the firewall policy are
//! synthetic, and no action touches a real process.

use eframe::egui;

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::netview::{PortsFilter, fake_ports};
use crate::top_tabs::{NetView, TabKey};

/// Reset the tab, show the demo machine and select `port`, when given.
fn open(app: &mut SweepLoomApp, picks: &mut TourPicks, port: Option<u16>) {
    app.nav = Nav::Network;
    crate::top_tabs::pick(app, TabKey::Network(NetView::Ports));
    if !picks.fake.ports {
        picks.skip = true;
        return;
    }
    app.net.ports = Default::default();
    app.net.ports.inject_fake(fake_ports());
    if let Some(port) = port {
        app.net.ports.select_port(port);
    }
}

fn demo(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, None);
}

/// Remote Desktop: open to the world, owned by a shared service host.
fn exposed(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(3389));
}

/// A dev server the user may stop.
fn stoppable(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(5173));
}

/// A port a block rule keeps local.
fn blocked(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(8888));
}

/// Allow rule on Private networks plus block rule on Public networks: the
/// most exposed profile is reported.
fn profiles(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(8000));
}

/// File sharing is owned by the System process, which rules name `App=System`.
fn kernel(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(445));
}

/// A UDP port: the Watch rule looks at TCP listeners only.
fn udp(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(5353));
}

fn confirm(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(5173));
    app.net.ports.ask_stop();
}

fn internet(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Some(7070));
    app.net.ports.set_filter(PortsFilter::Internet);
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let network = Nav::Network;
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot("network-ports-demo", network, demo, 4, true),
        shot("network-ports-exposed", network, exposed, 4, true),
        shot("network-ports-stoppable", network, stoppable, 4, true),
        shot("network-ports-blocked", network, blocked, 4, true),
        shot("network-ports-internet", network, internet, 4, true),
        shot("network-ports-confirm", network, confirm, 4, true),
        shot("network-ports-profiles", network, profiles, 4, true),
        shot("network-ports-kernel", network, kernel, 4, true),
        shot("network-ports-udp", network, udp, 4, true),
        // Wide enough for the details to dock beside the table.
        sized(
            shot("network-ports-wide", network, stoppable, 4, true),
            1700.0,
            900.0,
        ),
        small(shot("network-ports-demo-880", network, demo, 4, true)),
        small(shot("network-ports-exposed-880", network, exposed, 4, true)),
        small(shot("network-ports-confirm-880", network, confirm, 4, true)),
    ]
}
