//! The Explorer shots: filters, the map, its empty state and a tool chip. They need
//! `SWEEPLOOM_SHOTS_FAKE=explorer` to show the made-up scan, and read nothing from the disk.

use eframe::egui;

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::native_cleanup::{Filter, Pane};
use crate::nav::Nav;

#[path = "shots_explorer_fake.rs"]
mod fake;

/// The made-up scan stands in for the saved one, with the made-up home for the catalog rules.
fn seed(app: &mut SweepLoomApp, picks: &TourPicks) {
    app.nav = Nav::Cleanup;
    if !picks.fake.explorer {
        return;
    }
    app.locations.home = fake::home();
    app.scan_root = crate::format::short_path(&fake::root());
    app.inventory = Some(fake::report());
    app.inventory_at = Some(crate::scan_history::now_ms().saturating_sub(2 * 86_400_000));
    app.inventory_cached = true;
    app.inventory_error = None;
    // A 512 GB drive with 150 GB scanned: the rest is free, nothing is unread.
    app.volumes = vec![(fake::root(), 512 << 30, 362 << 30)];
    app.selected_explorer.clear();
    app.expanded_explorer.clear();
    app.explorer_folder = None;
    for path in [fake::root().join("Users"), fake::home()] {
        app.expanded_explorer
            .insert(crate::screens::path_key(&path));
    }
}

fn map(ctx: &egui::Context, on: bool, zoom: Option<std::path::PathBuf>) {
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new("sweeploom-disk-map"), on);
        match zoom {
            Some(path) => data.insert_temp(egui::Id::new("sweeploom-disk-zoom"), path),
            None => {
                data.remove::<std::path::PathBuf>(egui::Id::new("sweeploom-disk-zoom"));
            }
        }
    });
}

fn explorer(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    seed(app, picks);
    map(ctx, false, None);
    app.pick_filter(Filter::All);
}

fn build(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    seed(app, picks);
    map(ctx, false, None);
    app.pick_filter(Filter::BuildOutput);
    let github = fake::home().join("Documents").join("GitHub");
    app.selected_explorer
        .insert(github.join("alpha").join("target"));
    app.selected_explorer
        .insert(github.join("beta").join("node_modules"));
}

fn sunburst(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    seed(app, picks);
    map(ctx, true, None);
}

fn zoomed(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    seed(app, picks);
    map(ctx, true, Some(fake::home()));
    app.explorer_folder = Some(fake::home());
}

fn empty(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::Cleanup;
    map(ctx, false, None);
    app.inventory = None;
    app.inventory_at = None;
    app.inventory_error = None;
}

fn docker(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    seed(app, picks);
    map(ctx, false, None);
    app.native_cleanup.fake_tool_listing(Pane::Docker);
    app.pick_filter(Filter::Tool(Pane::Docker));
}

/// The App Store tour has no saved scan to show: walk the first granted folder.
fn start_store_scan(app: &mut SweepLoomApp) {
    let idle = app.inventory.is_none() && app.scan_rx.is_none() && !app.scan_root.is_empty();
    if crate::edition::STORE && idle {
        app.run_scan();
    }
}

fn explorer_store(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    explorer(app, ctx, picks);
    if !picks.fake.explorer {
        start_store_scan(app);
    }
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let cleanup = Nav::Cleanup;
    vec![
        shot("cleanup-explorer", cleanup, explorer_store, 3, true),
        shot("cleanup-explorer-build", cleanup, build, 3, true),
        shot("cleanup-explorer-map", cleanup, sunburst, 3, true),
        shot("cleanup-explorer-map-zoom", cleanup, zoomed, 3, true),
        shot("cleanup-explorer-empty", cleanup, empty, 2, true),
        shot("cleanup-explorer-docker", cleanup, docker, 3, false),
        sized(
            shot("cleanup-explorer-880", cleanup, explorer, 3, true),
            880.0,
            600.0,
        ),
    ]
}
