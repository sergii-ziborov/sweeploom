//! Setup functions for the screen shots: tab picks and Cleanup panes.

use eframe::egui;
use sweeploom_core::SessionId;

use super::{ShotSpec, TourPicks, none, shot, sized};
use crate::app::SweepLoomApp;

use crate::nav::Nav;
use crate::top_tabs::{NetView, SessionsView, TabKey};
pub(super) fn pick(app: &mut SweepLoomApp, key: TabKey) {
    app.nav = match key {
        TabKey::Cleanup(_) => Nav::Cleanup,
        TabKey::History(_) => Nav::History,
        TabKey::Sessions(_) => Nav::Sessions,
        TabKey::Network(_) => Nav::Network,
        TabKey::Browser(_) => Nav::Browser,
        TabKey::Watch(_) => Nav::Watch,
        TabKey::Settings(_) => Nav::Settings,
        TabKey::Disks(_) => Nav::Disks,
        TabKey::Vault(_) => Nav::Vault,
    };
    crate::top_tabs::pick(app, key);
}

pub(super) fn largest_session(app: &mut SweepLoomApp, picks: &mut TourPicks) -> Option<SessionId> {
    if picks.session.is_none() {
        picks.session = (app.sessions.iter())
            .filter(|session| session.kind.is_known_dev())
            .max_by_key(|session| session.rss_bytes)
            .map(|session| session.id);
    }
    picks.session
}

/// SweepLoom itself, then the members of the largest dev session: the owners
/// the synthetic flows are attributed to.
pub(super) fn net_owners(
    app: &mut SweepLoomApp,
    picks: &mut TourPicks,
) -> Vec<(sweeploom_core::ProcessKey, String)> {
    let me = std::process::id();
    let mut keys: Vec<_> = (app.snapshot.iter())
        .flat_map(|snapshot| snapshot.processes.iter())
        .filter(|process| process.pid == me)
        .map(|process| process.key)
        .collect();
    if let Some(id) = largest_session(app, picks)
        && let Some(session) = app.sessions.iter().find(|session| session.id == id)
    {
        keys.extend(session.processes.iter().copied());
    }
    let mut seen = std::collections::HashSet::new();
    keys.retain(|key| seen.insert(*key));
    let Some(snapshot) = app.snapshot.as_ref() else {
        return Vec::new();
    };
    (keys.into_iter())
        .filter_map(|key| {
            let process = snapshot.processes.iter().find(|p| p.key == key)?;
            Some((key, process.name.clone()))
        })
        .take(3)
        .collect()
}

fn sessions(app: &mut SweepLoomApp, view: SessionsView, picks: &mut TourPicks) {
    pick(app, TabKey::Sessions(view));
    app.selected_session = largest_session(app, picks);
}

fn sessions_dev(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    sessions(app, SessionsView::Dev, picks);
}

fn sessions_detail(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    sessions(app, SessionsView::Dev, picks);
    if let Some(id) = app.selected_session {
        let tab = crate::inspect::InspectTab::Overview;
        app.inspect
            .open(crate::inspect::Subject::Session(id), tab, None);
    }
}

fn sessions_all(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    sessions(app, SessionsView::AllApps, picks);
}

fn sessions_tree(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    sessions(app, SessionsView::Tree, picks);
}

fn history_activity(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::History;
    app.history_view = crate::screens::HistoryView::Activity;
}

fn history_scans(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::History;
    app.history_view = crate::screens::HistoryView::DiskScans;
}

/// Cleanup pane numbers follow `NativeCleanup::apply_shot`.
fn cleanup(app: &mut SweepLoomApp, pane: usize) {
    app.nav = Nav::Cleanup;
    app.native_cleanup.apply_shot(pane);
}

macro_rules! cleanup_setup {
    ($name:ident, $pane:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
            cleanup(app, $pane);
        }
    };
}
cleanup_setup!(cleanup_output, 0);
cleanup_setup!(cleanup_docker, 1);
cleanup_setup!(cleanup_ios, 2);
cleanup_setup!(cleanup_build, 3);
cleanup_setup!(cleanup_apps, 4);
cleanup_setup!(cleanup_models, 5);
cleanup_setup!(cleanup_data, 6);
cleanup_setup!(cleanup_projects, 7);

fn explorer_map(on: bool, ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("sweeploom-disk-map"), on));
}

fn cleanup_explorer(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    cleanup(app, 8);
    explorer_map(false, ctx);
    start_store_scan(app);
}

fn cleanup_explorer_map(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    cleanup(app, 8);
    explorer_map(true, ctx);
    start_store_scan(app);
}

/// The App Store tour has no saved scan to show: walk the first granted folder.
fn start_store_scan(app: &mut SweepLoomApp) {
    let idle = app.inventory.is_none() && app.scan_rx.is_none() && !app.scan_root.is_empty();
    if crate::edition::STORE && idle {
        app.run_scan();
    }
}

fn network(app: &mut SweepLoomApp, view: NetView) {
    pick(app, TabKey::Network(view));
}

macro_rules! network_setup {
    ($name:ident, $view:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
            network(app, $view);
        }
    };
}
network_setup!(network_processes, NetView::Processes);

/// The Flows tab, listeners hidden as they are by default.
fn network_flows(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    network(app, NetView::Flows);
    app.net.ui.listeners = false;
    app.net.ui.sort = crate::netview::FlowSort::default();
}

/// The Flows tab with the listening and bound sockets switched on.
fn network_flows_listeners(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    network(app, NetView::Flows);
    app.net.ui.listeners = true;
    // Listeners are the oldest rows; sorted by Remote they come first, as *.
    app.net.ui.sort = crate::netview::FlowSort {
        col: crate::netview::FlowCol::Remote,
        desc: false,
    };
}
/// The Flows tab filtered to a port that only a listener holds, listeners hidden.
fn network_flows_hint(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    network(app, NetView::Flows);
    app.net.ui.listeners = false;
    app.net.ui.filter = "port:9229".to_owned();
}
network_setup!(network_map, NetView::Map);
/// The Ports tab on the live (or fake net) sockets, after any demo data.
fn network_listening(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    network(app, NetView::Ports);
    app.net.ports = Default::default();
}

/// The Flows tab with the busiest fixture flow selected.
fn network_flows_selected(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    network(app, NetView::Flows);
    super::seed_net(app, picks, false);
    app.net.ui.listeners = false;
    app.net.ui.sort = crate::netview::FlowSort::default();
    app.net.ui.selected = app.net.showcase_flow();
}

fn browser(app: &mut SweepLoomApp, pane: crate::screens::BrowserPane) {
    pick(app, TabKey::Browser(pane));
}

fn browser_trees(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Trees);
}

fn browser_tabs(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Tabs);
}

fn browser_later(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Later);
}

/// Overview through Browser, in tour order.
pub(super) fn shots() -> Vec<ShotSpec> {
    let (cleanup, network) = (Nav::Cleanup, Nav::Network);
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot("overview", Nav::Overview, none, 3, true),
        shot("sessions-dev", Nav::Sessions, sessions_dev, 3, false),
        shot("sessions-detail", Nav::Sessions, sessions_detail, 3, false),
        shot("sessions-all", Nav::Sessions, sessions_all, 3, false),
        shot("sessions-tree", Nav::Sessions, sessions_tree, 3, false),
        shot("history-activity", Nav::History, history_activity, 5, true),
        shot("history-scans", Nav::History, history_scans, 5, true),
        shot("cleanup-output", cleanup, cleanup_output, 8, true),
        shot("cleanup-projects", cleanup, cleanup_projects, 8, true),
        shot("cleanup-docker", cleanup, cleanup_docker, 5, false),
        shot("cleanup-ios", cleanup, cleanup_ios, 5, false),
        shot("cleanup-build", cleanup, cleanup_build, 5, true),
        shot("cleanup-apps", cleanup, cleanup_apps, 5, true),
        shot("cleanup-models", cleanup, cleanup_models, 5, true),
        shot("cleanup-data", cleanup, cleanup_data, 5, true),
        shot("cleanup-explorer", cleanup, cleanup_explorer, 5, true),
        shot(
            "cleanup-explorer-map",
            cleanup,
            cleanup_explorer_map,
            5,
            true,
        ),
        shot("network-processes", network, network_processes, 6, true),
        shot("network-flows", network, network_flows, 6, true),
        shot("network-flows-hint", network, network_flows_hint, 6, true),
        shot("network-map", network, network_map, 6, true),
        shot("network-listening", network, network_listening, 6, true),
        shot(
            "network-flows-selected",
            network,
            network_flows_selected,
            6,
            true,
        ),
        shot(
            "network-flows-listeners",
            network,
            network_flows_listeners,
            6,
            true,
        ),
        small(shot(
            "network-processes-880",
            network,
            network_processes,
            6,
            true,
        )),
        small(shot("network-flows-880", network, network_flows, 6, true)),
        small(shot(
            "network-flows-selected-880",
            network,
            network_flows_selected,
            6,
            true,
        )),
        small(shot(
            "network-flows-listeners-880",
            network,
            network_flows_listeners,
            6,
            true,
        )),
        small(shot("network-map-880", network, network_map, 6, true)),
        small(shot(
            "network-listening-880",
            network,
            network_listening,
            6,
            true,
        )),
        shot("browser-trees", Nav::Browser, browser_trees, 3, false),
        shot("browser-tabs", Nav::Browser, browser_tabs, 3, false),
        shot("browser-later", Nav::Browser, browser_later, 3, false),
    ]
}
