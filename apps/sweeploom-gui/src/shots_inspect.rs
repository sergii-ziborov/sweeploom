//! Setup functions for the Inspector and header shots.

use eframe::egui;
use sweeploom_core::ProcessKey;

use super::setup::{largest_session, pick};
use super::{ShotSpec, TourPicks, fake, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Nav;
use crate::top_tabs::{CleanupTab, TabKey};
fn own_key(app: &SweepLoomApp, picks: &mut TourPicks) -> Option<ProcessKey> {
    if picks.own.is_none() {
        let me = std::process::id();
        picks.own = (app.snapshot.as_ref())
            .and_then(|snapshot| snapshot.processes.iter().find(|p| p.pid == me))
            .map(|process| process.key);
    }
    picks.own
}

/// Open the modal on SweepLoom's own process, or mark the shot skipped.
fn inspect_own(
    app: &mut SweepLoomApp,
    picks: &mut TourPicks,
    tab: InspectTab,
) -> Option<ProcessKey> {
    let Some(key) = own_key(app, picks) else {
        eprintln!("shots: own process not in the snapshot; skipping");
        picks.skip = true;
        return None;
    };
    app.inspect.open(Subject::Process(key), tab, None);
    Some(key)
}

fn inspect_overview(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    inspect_own(app, picks, InspectTab::Overview);
}

fn inspect_network(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    super::seed_net(app, picks, false);
    inspect_own(app, picks, InspectTab::Network);
}

fn inspect_network_bytes(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    super::seed_net(app, picks, true);
    inspect_own(app, picks, InspectTab::Network);
}

fn inspect_network_map(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    super::seed_net(app, picks, false);
    if let Some(key) = own_key(app, picks) {
        app.inspect.open_map(Subject::Process(key), None);
    } else {
        picks.skip = true;
    }
}

/// The busiest fixture flow, selected in the modal.
fn inspect_flow_selected(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    super::seed_net(app, picks, false);
    match app.net.showcase_flow() {
        Some(flow) => app.inspect.open_flow(flow.owner, flow, None),
        None => {
            eprintln!("shots: no fake flows; skipping");
            picks.skip = true;
        }
    }
}

fn inspect_disk(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    inspect_own(app, picks, InspectTab::Disk);
}

fn inspect_disk_partial(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let key = inspect_own(app, picks, InspectTab::Disk);
    if let Some(key) = key.filter(|_| picks.fake.disk) {
        fake::partial_disk(app, key);
    }
}

fn inspect_disk_fixture(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let key = inspect_own(app, picks, InspectTab::Disk);
    if let Some(key) = key.filter(|_| picks.fake.disk) {
        fake::denied_disk(app, key);
    }
}

/// A protected system process: pid 4 on Windows, pid 1 elsewhere.
fn inspect_disk_denied(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let pid = if cfg!(windows) { 4 } else { 1 };
    let key = (app.snapshot.as_ref())
        .and_then(|snapshot| snapshot.processes.iter().find(|p| p.pid == pid))
        .map(|process| process.key);
    match key {
        Some(key) => app
            .inspect
            .open(Subject::Process(key), InspectTab::Disk, None),
        None => {
            eprintln!("shots: pid {pid} not in the snapshot; skipping");
            picks.skip = true;
        }
    }
}

/// The store keeps only live processes, so no ended process can be named.
fn inspect_exited(_: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    eprintln!("shots: no ended process in the history store; skipping");
    picks.skip = true;
}

fn inspect_session(app: &mut SweepLoomApp, picks: &mut TourPicks, tab: InspectTab) {
    match largest_session(app, picks) {
        Some(id) => app.inspect.open(Subject::Session(id), tab, None),
        None => {
            eprintln!("shots: no dev session; skipping");
            picks.skip = true;
        }
    }
}

fn inspect_session_overview(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    inspect_session(app, picks, InspectTab::Overview);
}

fn inspect_session_network(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    super::seed_net(app, picks, false);
    inspect_session(app, picks, InspectTab::Network);
}

fn inspect_session_disk(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    inspect_session(app, picks, InspectTab::Disk);
}

fn header_cleanup(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    pick(app, TabKey::Cleanup(CleanupTab::Output));
}

fn header_overflow(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    pick(app, TabKey::Cleanup(CleanupTab::Output));
    egui::Popup::open_id(ctx, crate::chrome::overflow_popup_id());
}

/// Inspector and header shots, in tour order.
pub(super) fn shots() -> Vec<ShotSpec> {
    let (n, cleanup) = (Nav::Overview, Nav::Cleanup);
    vec![
        shot("inspect-process-overview", n, inspect_overview, 4, true),
        shot("inspect-network-counts", n, inspect_network, 4, true),
        shot("inspect-network-bytes", n, inspect_network_bytes, 4, true),
        shot("inspect-network-map", n, inspect_network_map, 4, true),
        shot("inspect-flow-selected", n, inspect_flow_selected, 4, true),
        shot("inspect-process-disk", n, inspect_disk, 6, true),
        shot("inspect-disk-loading", n, inspect_disk, 0, false),
        shot("inspect-disk-partial", n, inspect_disk_partial, 2, false),
        shot(
            "inspect-disk-io-only-denied",
            n,
            inspect_disk_fixture,
            2,
            false,
        ),
        shot("inspect-disk-denied", n, inspect_disk_denied, 5, false),
        shot("inspect-process-exited", n, inspect_exited, 3, true),
        shot(
            "inspect-session-overview",
            n,
            inspect_session_overview,
            4,
            false,
        ),
        shot(
            "inspect-session-network",
            n,
            inspect_session_network,
            4,
            false,
        ),
        shot("inspect-session-disk", n, inspect_session_disk, 7, false),
        sized(
            shot("inspect-min-size", n, inspect_network, 4, true),
            880.0,
            600.0,
        ),
        sized(
            shot("header-compact", cleanup, header_cleanup, 4, true),
            900.0,
            700.0,
        ),
        sized(
            shot("header-overflow-open", cleanup, header_overflow, 3, true),
            880.0,
            600.0,
        ),
    ]
}
