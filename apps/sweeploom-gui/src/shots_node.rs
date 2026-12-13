//! Sankey node modal shots (K.3, F.3): the map with a node open, and the same
//! over the Inspector. They use the fake `net` history.

use eframe::egui;

use super::setup::{largest_session, pick};
use super::{ShotSpec, TourPicks, seed_net, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::nav::Nav;
use crate::netview::{NodeOpen, NodeTab, Showcase};
use crate::top_tabs::{NetView, TabKey};

/// The Network map with `which` open on `tab`. `bytes` seeds per-connection
/// byte counts, so the Traffic rows and columns show.
fn open(app: &mut SweepLoomApp, picks: &mut TourPicks, which: Showcase, tab: NodeTab, bytes: bool) {
    seed_net(app, picks, bytes);
    pick(app, TabKey::Network(NetView::Map));
    let Some(node) = app.net.showcase_node(which) else {
        eprintln!("shots: no fake flows for the node modal; skipping");
        picks.skip = true;
        return;
    };
    let mut open = NodeOpen::new(node, bytes, false);
    open.tab = tab;
    app.net.ui.node = Some(open);
}

fn node_app(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::App, NodeTab::Details, true);
}

fn node_service(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Service, NodeTab::Details, false);
}

fn node_dest(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Dest, NodeTab::Details, false);
}

fn node_other(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Other, NodeTab::Details, false);
}

fn node_connections(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Dest, NodeTab::Connections, true);
}

fn node_link(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Link, NodeTab::Details, true);
}

fn node_link_connections(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Showcase::Link, NodeTab::Connections, true);
}

/// The Inspector on Network > Map with a destination node over it.
fn inspect_node(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    seed_net(app, picks, false);
    let subject = match largest_session(app, picks) {
        Some(id) => Subject::Session(id),
        None => match app.net.showcase_flow() {
            Some(flow) => Subject::Process(flow.owner),
            None => {
                eprintln!("shots: no fake flows to inspect; skipping");
                picks.skip = true;
                return;
            }
        },
    };
    app.inspect.open_map(subject, None);
    let node = app.net.showcase_node(Showcase::Dest);
    if let (Some(node), Some(net)) = (node, app.inspect.net_mut()) {
        net.node = Some(NodeOpen::new(node, false, false));
    }
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let net = Nav::Network;
    vec![
        shot("map-node-app", net, node_app, 3, true),
        shot("map-node-service", net, node_service, 3, true),
        shot("map-node-dest", net, node_dest, 3, true),
        shot("map-node-other", net, node_other, 3, true),
        sized(
            shot("map-node-connections", net, node_connections, 3, true),
            880.0,
            600.0,
        ),
        sized(
            shot("map-node-app-880", net, node_app, 3, true),
            880.0,
            600.0,
        ),
        shot("map-link-details", net, node_link, 3, true),
        shot("map-link-connections", net, node_link_connections, 3, true),
        sized(
            shot("map-link-details-880", net, node_link, 3, true),
            880.0,
            600.0,
        ),
        shot("inspect-map-node", Nav::Overview, inspect_node, 3, true),
    ]
}
