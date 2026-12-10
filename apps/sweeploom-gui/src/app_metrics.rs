//! Per-frame metric plumbing (frozen, Add-on M0): gate levels, live volume space, the metric modals.
//! Called once a frame from `SweepLoomApp::update` after `disks::tick`, and once from `on_exit`.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::disks::DisksView;
use crate::metrics_gate::{Level, Who};
use crate::nav::Nav;

/// Set the gate from the prefs and from what is on screen, fold in a finished volume read, and let
/// the metric modals run. Cheap: it never touches the disk or the OS itself.
pub(crate) fn tick(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let minimized = ctx.input(|input| input.viewport().minimized) == Some(true);
    app.gate.set_minimized(minimized);
    app.gate.set_power(app.prefs.power);
    app.gate.set_background(app.prefs.metrics_background);
    match app.nav {
        Nav::Overview => app.gate.want(Who::Host, Level::Visible),
        Nav::Disks if app.disks.view == DisksView::Drives => {
            app.gate.want(Who::Disks, Level::Visible)
        }
        _ => {}
    }
    if app.vitals.wants_live() {
        app.gate.want(Who::Host, Level::Live);
    }
    if crate::disks::activity::wants_live(app) {
        app.gate.want(Who::Disks, Level::Live);
    }
    if let Some(fresh) = app.volumes_live.poll(ctx, &app.gate, Instant::now()) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |span| u64::try_from(span.as_millis()).unwrap_or(0));
        crate::disks::activity::on_volumes(&mut app.disks.activity, &fresh, now_ms);
        if fresh != app.volumes {
            app.volumes = fresh;
        }
    }
    crate::vitals::tick(app, ctx);
}

/// Window closing: save metric history, then stop the recorders.
pub(crate) fn on_exit(app: &mut SweepLoomApp) {
    app.vitals.flush();
    app.gate.stop();
}

#[cfg(test)]
#[path = "app_metrics_tests.rs"]
mod tests;
