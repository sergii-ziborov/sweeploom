//! Watch shots (W.10, F.3): the screens, the markers and the toast, on fixture alerts.

use eframe::egui;

use super::setup::{net_owners, pick};
use super::{ShotSpec, TourPicks, seed_net, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Nav;
use crate::top_tabs::{NetView, TabKey};
use crate::watch::{WatchView, demo};

#[path = "shots_w2.rs"]
mod w2;

/// Seed the fake flows, then the fixture alerts when the tour asked for them.
/// The App Store edition has an inert engine and no fixtures.
fn seed(app: &mut SweepLoomApp, picks: &mut TourPicks) {
    seed_net(app, picks, false);
    if !picks.fake.watch || crate::edition::STORE {
        return;
    }
    let owners = net_owners(app, picks);
    let dests = demo::public_dests(&app.net.flows, owners.first().map(|(key, _)| *key));
    let mut alerts = demo::alerts(&owners, &dests);
    alerts.extend(crate::watch::demo_w2::alerts(std::time::SystemTime::now()));
    app.watch.inject_fake(alerts);
}

/// The fixtures plus agent activity and known-app polls (F1). The Claude Code
/// chips point at a real running session when there is one, so they open it.
fn seed_agents(app: &mut SweepLoomApp, picks: &mut TourPicks) {
    seed(app, picks);
    if !picks.fake.watch || crate::edition::STORE {
        return;
    }
    let claude = (app.sessions.iter())
        .find(|s| s.kind == sweeploom_core::SessionKind::ClaudeCode)
        .or_else(|| app.sessions.first())
        .and_then(|session| session.processes.first().copied());
    let owners = net_owners(app, picks);
    let dests = demo::public_dests(&app.net.flows, owners.first().map(|(key, _)| *key));
    let mut alerts = demo::alerts(&owners, &dests);
    alerts.extend(crate::watch::demo_agents::alerts(claude));
    app.watch.inject_fake(alerts);
}

fn agents(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.poll)
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn agent_detail(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| {
            alert
                .card
                .as_ref()
                .is_some_and(|c| c.command.contains("Bypass"))
        })
        .filter(|alert| alert.origin.as_ref().is_some_and(|o| o.trusted))
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn agent_decoded(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.card.as_ref().is_some_and(|c| c.decoded.is_some()))
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn agent_fake(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| {
            alert
                .origin
                .as_ref()
                .is_some_and(|o| !o.trusted && !o.tool.is_empty())
        })
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

/// An alert whose origin names a program that was not trusted as a session:
/// signed by another publisher, or only a helper tool (a dev server).
fn agent_anchor(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.origin.as_ref().is_some_and(|o| o.helper()))
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn agent_foreign(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    seed_agents(app, picks);
    let id = (app.watch.alerts().iter())
        .find(|alert| {
            alert.origin.as_ref().is_some_and(|o| {
                o.chain
                    .iter()
                    .any(|l| l.trust.warns() && l.publisher.is_some())
            })
        })
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn view(app: &mut SweepLoomApp, picks: &mut TourPicks, view: WatchView) {
    pick(app, TabKey::Watch(view));
    seed(app, picks);
}

fn select(app: &mut SweepLoomApp, rule: &str) {
    let id = (app.watch.alerts().iter())
        .find(|alert| alert.rule.id == rule)
        .map(|alert| alert.id);
    if let Some(id) = id {
        app.watch.select(id);
    }
}

fn alerts(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
}

fn alert_detail(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Alerts);
    select(app, "file.browser_secrets");
}

fn rules(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Rules);
    app.watch.show_rule("net.beacon");
}

fn packages(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    view(app, picks, WatchView::Packages);
}

fn package_details(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    egui::Popup::close_all(ctx);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new("shot-open-project-menu"), false);
    });
    view(app, picks, WatchView::Packages);
    app.advisory.show_installed_for_shot(true);
}

fn advisory_details(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    egui::Popup::close_all(ctx);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new("shot-open-project-menu"), false);
    });
    view(app, picks, WatchView::Packages);
    app.project_roots = vec![std::path::PathBuf::from("/work/Vivatrics/controller")];
    app.advisory.show_advisory_for_shot();
}

fn project_groups(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    egui::Popup::close_all(ctx);
    view(app, picks, WatchView::Packages);
    let parent = std::path::Path::new("/work/Vivatrics");
    app.project_roots = [
        "controller-toolkit",
        "bgp-speaker",
        "controller-rest-api",
        "cisco-sdep-docs",
        "controller",
    ]
    .into_iter()
    .map(|name| parent.join(name))
    .collect();
    app.advisory.show_project_menu_for_shot(ctx);
}

/// A new High alert, shown as a toast over Overview.
fn toast(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    app.nav = Nav::Overview;
    seed(app, picks);
    app.watch.fake_fresh();
}

fn map_markers(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Network(NetView::Map));
    seed(app, picks);
}

fn flows_markers(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Network(NetView::Flows));
    seed(app, picks);
    let name = (app.watch.alerts().iter())
        .find(|alert| alert.rule.id == "net.beacon")
        .map(|alert| alert.actor.name.clone());
    app.net.ui.filter = name.unwrap_or_default();
    // The beacon's connections are short: show closed ones, where its marker sits.
    app.net.ui.closed = true;
}

fn alert_chip(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    app.nav = Nav::Overview;
    seed(app, picks);
    let owner = net_owners(app, picks).first().map(|(key, _)| *key);
    match owner {
        Some(key) => app
            .inspect
            .open(Subject::Process(key), InspectTab::Overview, None),
        None => picks.skip = true,
    }
}

/// Watch in the App Store edition: the full-only card, then the Rules catalog.
/// Only the App Store tour takes these; the open-source tour has real screens.
fn store(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Alerts));
    picks.skip = !crate::edition::STORE;
}

fn store_rules(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Watch(WatchView::Rules));
    picks.skip = !crate::edition::STORE;
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let watch = Nav::Watch;
    let mut all = vec![
        shot("watch-alerts", watch, alerts, 2, false),
        shot("watch-alert-detail", watch, alert_detail, 2, false),
        sized(
            shot("watch-alert-detail-880", watch, alert_detail, 2, false),
            880.0,
            600.0,
        ),
        sized(
            shot("watch-alerts-880", watch, alerts, 2, false),
            880.0,
            600.0,
        ),
        shot("watch-agents", watch, agents, 3, false),
        sized(
            shot("watch-agents-880", watch, agents, 3, false),
            880.0,
            600.0,
        ),
        shot("watch-agent-detail", watch, agent_detail, 3, false),
        sized(
            shot("watch-agent-detail-880", watch, agent_detail, 3, false),
            880.0,
            600.0,
        ),
        shot("watch-agent-decoded", watch, agent_decoded, 3, false),
        shot("watch-agent-fake", watch, agent_fake, 3, false),
        shot("watch-agent-helper", watch, agent_anchor, 3, false),
        shot("watch-agent-foreign", watch, agent_foreign, 3, false),
        shot("watch-rules", watch, rules, 1, false),
        sized(
            shot("watch-rules-880", watch, rules, 1, false),
            880.0,
            600.0,
        ),
        shot("watch-packages", watch, packages, 1, false),
        shot("watch-package-details", watch, package_details, 1, false),
        sized(
            shot(
                "watch-package-details-880",
                watch,
                package_details,
                1,
                false,
            ),
            880.0,
            600.0,
        ),
        shot("watch-advisory-details", watch, advisory_details, 1, false),
        sized(
            shot(
                "watch-advisory-details-880",
                watch,
                advisory_details,
                1,
                false,
            ),
            880.0,
            600.0,
        ),
        shot("watch-project-groups", watch, project_groups, 1, false),
        sized(
            shot("watch-project-groups-880", watch, project_groups, 1, false),
            880.0,
            600.0,
        ),
        shot("watch-toast", Nav::Overview, toast, 2, false),
        shot("map-markers", Nav::Network, map_markers, 3, false),
        shot("flows-markers", Nav::Network, flows_markers, 2, false),
        shot("inspect-alert-chip", Nav::Overview, alert_chip, 2, false),
        shot("watch-store", watch, store, 1, true),
        shot("watch-store-rules", watch, store_rules, 1, true),
    ];
    all.extend(w2::list());
    all
}
