//! The shot table and its setup functions. Each setup runs once per shot.

use eframe::egui;
use sweeploom_core::{ProcessKey, SessionId};

#[path = "shots_activity.rs"]
mod activity;
#[path = "shots_dialog.rs"]
mod dialog;
#[path = "shots_disks.rs"]
mod disks;
#[path = "shots_explorer.rs"]
mod explorer;
#[path = "shots_inspect.rs"]
mod inspect;
#[path = "shots_layout.rs"]
mod layout;
#[path = "shots_multi.rs"]
mod multi;
#[path = "shots_node.rs"]
mod node;
#[path = "shots_ports.rs"]
mod ports;
#[path = "shots_rewind.rs"]
mod rewind;
#[path = "shots_rewind_net.rs"]
mod rewind_net;
#[path = "shots_rewind_r0.rs"]
mod rewind_r0;
#[path = "shots_rewind_views.rs"]
mod rewind_views;
#[path = "shots_sessions.rs"]
mod sessions;
#[path = "shots_setup.rs"]
mod setup;
#[path = "shots_sync.rs"]
mod sync;
#[path = "shots_titles.rs"]
mod titles;
#[path = "shots_tray.rs"]
mod tray;
#[path = "shots_vault.rs"]
mod vault;
#[path = "shots_vitals.rs"]
mod vitals;
#[path = "shots_watch.rs"]
mod watch;

use super::fake;
use crate::app::SweepLoomApp;
use crate::nav::Nav;

/// Values a setup picked, kept so a retake in another theme reuses them.
#[derive(Default)]
pub(super) struct TourPicks {
    /// SweepLoom's own process.
    pub own: Option<ProcessKey>,
    /// Largest dev session.
    pub session: Option<SessionId>,
    /// Set by a setup when its shot cannot be taken.
    pub skip: bool,
    /// Synthetic data the tour asked for.
    pub fake: fake::Fake,
}

type Setup = fn(&mut SweepLoomApp, &egui::Context, &mut TourPicks);

/// Replace the live flow history with the deterministic one when the tour asked
/// for `net`, with or without per-connection bytes.
pub(super) fn seed_net(app: &mut SweepLoomApp, picks: &mut TourPicks, bytes: bool) {
    if !picks.fake.net {
        return;
    }
    let owners = setup::net_owners(app, picks);
    if owners.is_empty() {
        eprintln!("shots: no process to attribute fake flows to");
        return;
    }
    app.net.inject_fake(&owners, bytes);
}

/// Keep the made-up Inspector sessions in the live sample when the tour asked
/// for `inspector`. Called every frame.
pub(super) fn overlay_fake(app: &mut SweepLoomApp, picks: &TourPicks) {
    if picks.fake.inspector {
        sessions::overlay(app);
    }
}

/// One screenshot of the tour.
pub(super) struct ShotSpec {
    pub name: &'static str,
    pub nav: Nav,
    pub setup: Setup,
    pub settle_s: u64,
    /// Taken in the App Store edition too.
    pub store: bool,
    /// Window size; `None` keeps the tour size.
    pub size: Option<egui::Vec2>,
}

pub(super) const fn shot(
    name: &'static str,
    nav: Nav,
    setup: Setup,
    settle_s: u64,
    store: bool,
) -> ShotSpec {
    ShotSpec {
        name,
        nav,
        setup,
        settle_s,
        store,
        size: None,
    }
}

pub(super) const fn sized(mut spec: ShotSpec, width: f32, height: f32) -> ShotSpec {
    spec.size = Some(egui::vec2(width, height));
    spec
}

pub(super) fn none(_: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {}

/// Every shot, in tour order. Names follow the redesign spec.
pub(super) fn table() -> Vec<ShotSpec> {
    let mut all = setup::shots();
    all.extend(explorer::list());
    all.extend(inspect::shots());
    all.extend(multi::shots());
    all.extend(dialog::list());
    all.extend(disks::list());
    all.extend(layout::list());
    all.extend(node::list());
    all.extend(ports::list());
    all.extend(watch::list());
    all.extend(vault::list());
    all.extend(sync::list());
    all.extend(tray::list());
    all.extend(vitals::list());
    all.extend(activity::list());
    all.extend(rewind::list());
    all.extend(rewind_views::list());
    all.extend(rewind_net::list());
    all.extend(rewind_r0::list());
    all.extend([shot("ai", Nav::Ai, none, 60, true)]);
    all
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_store_keeps_the_spec_exclusions() {
        let table = table();
        let mut names: Vec<_> = table.iter().map(|spec| spec.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), table.len());
        for spec in &table {
            let hidden_in_store = spec.name.starts_with("sessions-")
                || spec.name.starts_with("disk-confirm-")
                || spec.name.starts_with("browser-")
                || spec.name.starts_with("inspect-session-")
                || spec.name.starts_with("inspect-disk-")
                || spec.name.starts_with("disks-op-")
                || spec.name.starts_with("disks-layout")
                || spec.name.starts_with("disks-health")
                || spec.name.starts_with("sync-")
                || (spec.name.starts_with("disks-activity") && spec.name != "disks-activity-store")
                || spec.name.starts_with("tray-panel")
                || (spec.name.starts_with("watch-") && !spec.name.starts_with("watch-store"))
                || spec.name.starts_with("rewind-ports-")
                || spec.name.starts_with("rewind-watch-")
                || spec.name.starts_with("rewind-r0-")
                || matches!(
                    spec.name,
                    "disks-drives-hdd"
                        | "disks-drives-free"
                        | "vault-hello"
                        | "vitals-cpu-apps"
                        | "vitals-disk-activity"
                        | "vitals-network-apps"
                        | "vitals-gpu"
                        | "vitals-idle"
                        | "disks-drives-spark"
                        | "vault-approval"
                        | "settings-drive-sync"
                        | "cleanup-explorer-docker"
                        | "map-markers"
                        | "flows-markers"
                        | "inspect-alert-chip"
                        | "watch-toast"
                );
            assert_eq!(spec.store, !hidden_in_store, "{}", spec.name);
        }
    }
}
