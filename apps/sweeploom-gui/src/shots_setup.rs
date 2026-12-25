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

fn browser_pages(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Pages);
    app.browser.titles.pin(super::titles::edge_titles());
}

fn browser_trees(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Processes);
    app.browser.process_view = crate::screens::ProcessView::Tree;
}

fn browser_tabs(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    browser(app, crate::screens::BrowserPane::Processes);
    app.browser.process_view = crate::screens::ProcessView::Flat;
    app.browser.titles.pin(super::titles::edge_titles());
}

fn browser_flat(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    browser_tabs(app, ctx, picks);
}

/// Overview through Browser, in tour order.
fn startup(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.startup
        .report
        .seed(crate::screens::inventory_fixtures::startup());
    app.startup.selected = None;
    app.startup.detail_tab = crate::screens::inventory_view::DetailTab::Overview;
}

fn startup_detail(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    startup(app, ctx, picks);
    app.startup.selected = Some("fixture:startup:0".to_owned());
}

fn startup_resources(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    startup_detail(app, ctx, picks);
    app.startup.detail_tab = crate::screens::inventory_view::DetailTab::Resources;
}

fn services(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.services
        .report
        .seed(crate::screens::inventory_fixtures::services());
    app.services.selected = None;
    app.services.detail_tab = crate::screens::inventory_view::DetailTab::Overview;
}

fn service_detail(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    services(app, ctx, picks);
    app.services.selected = Some("Dnscache".to_owned());
}

fn service_resources(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    service_detail(app, ctx, picks);
    let matched = crate::screens::inventory_fixtures::services()
        .services
        .into_iter()
        .find(|service| {
            service.pid != 0
                && app.snapshot.as_ref().is_some_and(|snapshot| {
                    snapshot
                        .processes
                        .iter()
                        .any(|process| process.pid == service.pid)
                })
        })
        .map(|service| service.name);
    if let Some(name) = matched {
        app.services.selected = Some(name);
    }
    app.services.detail_tab = crate::screens::inventory_view::DetailTab::Resources;
}

pub(super) fn shots() -> Vec<ShotSpec> {
    let network = Nav::Network;
    let small = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot("overview", Nav::Overview, none, 3, true),
        shot("sessions-dev", Nav::Sessions, sessions_dev, 3, false),
        shot("sessions-detail", Nav::Sessions, sessions_detail, 3, false),
        shot("sessions-all", Nav::Sessions, sessions_all, 3, false),
        shot("sessions-tree", Nav::Sessions, sessions_tree, 3, false),
        shot("history-activity", Nav::History, history_activity, 5, true),
        shot("history-scans", Nav::History, history_scans, 5, true),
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
        shot("browser-tree", Nav::Browser, browser_trees, 3, false),
        shot("browser-pages", Nav::Browser, browser_pages, 3, false),
        small(shot(
            "browser-pages-880",
            Nav::Browser,
            browser_pages,
            3,
            false,
        )),
        shot("browser-flat", Nav::Browser, browser_flat, 3, false),
        small(shot(
            "browser-flat-880",
            Nav::Browser,
            browser_flat,
            3,
            false,
        )),
        shot("startup", Nav::Startup, startup, 1, true),
        small(shot("startup-880", Nav::Startup, startup, 1, true)),
        shot("startup-detail", Nav::Startup, startup_detail, 1, true),
        small(shot(
            "startup-detail-880",
            Nav::Startup,
            startup_detail,
            1,
            true,
        )),
        shot(
            "startup-resources",
            Nav::Startup,
            startup_resources,
            1,
            true,
        ),
        small(shot(
            "startup-resources-880",
            Nav::Startup,
            startup_resources,
            1,
            true,
        )),
        shot("services", Nav::Services, services, 1, true),
        small(shot("services-880", Nav::Services, services, 1, true)),
        shot("service-detail", Nav::Services, service_detail, 1, true),
        small(shot(
            "service-detail-880",
            Nav::Services,
            service_detail,
            1,
            true,
        )),
        shot(
            "service-resources",
            Nav::Services,
            service_resources,
            1,
            true,
        ),
        small(shot(
            "service-resources-880",
            Nav::Services,
            service_resources,
            1,
            true,
        )),
    ]
}
