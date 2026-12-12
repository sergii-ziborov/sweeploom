//! The shot table and its setup functions. Each setup runs once per shot.

use eframe::egui;
use sweeploom_core::{ProcessKey, SessionId};

#[path = "shots_dialog.rs"]
mod dialog;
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
#[path = "shots_titles.rs"]
mod titles;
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
    all.extend(inspect::shots());
    all.extend(multi::shots());
    all.extend(dialog::list());
    all.extend(layout::list());
    all.extend(node::list());
    all.extend(ports::list());
    all.extend(watch::list());
    all.extend(rewind::list());
    all.extend(rewind_views::list());
    all.extend(rewind_net::list());
    all.extend(rewind_r0::list());
    all.extend([
        shot("vault", Nav::Vault, none, 3, true),
        shot("ai", Nav::Ai, none, 60, true),
    ]);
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
                || (spec.name.starts_with("watch-") && !spec.name.starts_with("watch-store"))
                || spec.name.starts_with("rewind-ports-")
                || spec.name.starts_with("rewind-watch-")
                || spec.name.starts_with("rewind-r0-")
                || matches!(
                    spec.name,
                    "cleanup-docker"
                        | "cleanup-docker-880"
                        | "cleanup-ios"
                        | "map-markers"
                        | "flows-markers"
                        | "inspect-alert-chip"
                        | "watch-toast"
                );
            assert_eq!(spec.store, !hidden_in_store, "{}", spec.name);
        }
    }
}
