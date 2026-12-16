//! Layout shots of the no-page-scroll package (S.3, F.3): the small-window
//! variants and the screens that were re-laid out.

use eframe::egui;

use super::setup::{largest_session, pick};
#[path = "shots_layout_fake.rs"]
mod fake;
use super::{ShotSpec, TourPicks, none, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::{SessionsView, SettingsView, TabKey};

/// The smallest window the app allows.
const MIN: (f32, f32) = (880.0, 600.0);

fn settings(app: &mut SweepLoomApp, view: SettingsView) {
    pick(app, TabKey::Settings(view));
}

macro_rules! settings_setup {
    ($name:ident, $view:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
            settings(app, $view);
        }
    };
}
settings_setup!(settings_appearance, SettingsView::Appearance);
settings_setup!(settings_background, SettingsView::Background);
settings_setup!(settings_quick_fill, SettingsView::QuickFill);
settings_setup!(settings_about, SettingsView::About);

fn sessions_dev(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    pick(app, TabKey::Sessions(SessionsView::Dev));
    app.selected_session = largest_session(app, picks);
}

fn cleanup_docker(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::Cleanup;
    app.native_cleanup.apply_shot(1);
}

fn vault_unlocked(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::Vault;
    fake::unlocked_vault(app, ctx);
}

fn disk_scans(app: &mut SweepLoomApp, _: &egui::Context, _: &mut TourPicks) {
    app.nav = Nav::History;
    app.history_view = crate::screens::HistoryView::DiskScans;
    fake::disk_scans(app);
}

/// The Inspector on the largest dev session's biggest member.
fn inspect_overview(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let member = largest_session(app, picks)
        .and_then(|id| app.sessions.iter().find(|session| session.id == id))
        .and_then(|session| session.processes.first().copied());
    match member {
        Some(key) => app.inspect.open(
            crate::inspect::Subject::Process(key),
            crate::inspect::InspectTab::Overview,
            None,
        ),
        None => picks.skip = true,
    }
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let small = |spec: ShotSpec| sized(spec, MIN.0, MIN.1);
    vec![
        small(shot("overview-880", Nav::Overview, none, 4, true)),
        sized(
            shot("overview-compact", Nav::Overview, none, 4, true),
            1200.0,
            680.0,
        ),
        small(shot("sessions-880", Nav::Sessions, sessions_dev, 3, false)),
        small(shot(
            "cleanup-docker-880",
            Nav::Cleanup,
            cleanup_docker,
            3,
            false,
        )),
        shot(
            "settings-appearance",
            Nav::Settings,
            settings_appearance,
            1,
            true,
        ),
        shot(
            "settings-background",
            Nav::Settings,
            settings_background,
            1,
            true,
        ),
        shot(
            "settings-quick-fill",
            Nav::Settings,
            settings_quick_fill,
            1,
            true,
        ),
        shot("settings-about", Nav::Settings, settings_about, 1, true),
        small(shot(
            "settings-880",
            Nav::Settings,
            settings_appearance,
            1,
            true,
        )),
        small(shot(
            "vault-unlocked-880",
            Nav::Vault,
            vault_unlocked,
            1,
            true,
        )),
        shot("disk-scans", Nav::History, disk_scans, 1, true),
        small(shot(
            "inspect-overview-880",
            Nav::Overview,
            inspect_overview,
            3,
            true,
        )),
    ]
}
