//! Shots of Drive Sync (I.3). Owner: package B3.
//!
//! Needs `SWEEPLOOM_SHOTS_FAKE=sync`: the fake drives are Backup-64 (running at 42%), KEY (armed)
//! and Archive-2TB (absent). Without the token the page shows its empty state and the dialog shots
//! are skipped. No device is touched and nothing is written.

use eframe::egui;

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::drives::{Scene, ShotDialog};
use crate::nav::Nav;
use crate::top_tabs::{SettingsView, VaultView};

/// The Drive Sync tab over the fake drives, with no dialog.
fn open(app: &mut SweepLoomApp, picks: &TourPicks, scene: Scene) {
    app.vault_view = VaultView::Sync;
    app.drives.close_dialogs();
    if picks.fake.sync {
        app.drives.inject_shot_fake(scene);
    }
}

fn drives(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Scene::Running);
}

fn key(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Scene::Running);
    app.drives.select_fake(1);
}

fn review(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Scene::Review);
}

fn dialog(app: &mut SweepLoomApp, picks: &mut TourPicks, which: ShotDialog) {
    open(app, picks, Scene::Running);
    if picks.fake.sync {
        app.drives.show_shot_dialog(which);
    } else {
        picks.skip = true;
    }
}

fn editor(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    dialog(app, picks, ShotDialog::Editor);
}

fn preview(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    dialog(app, picks, ShotDialog::Preview);
}

fn report(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    dialog(app, picks, ShotDialog::Report);
}

/// Settings › Drive Sync with test mode on, over the fake drives.
fn settings(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    app.drives.close_dialogs();
    app.settings_view = SettingsView::DriveSync;
    if picks.fake.sync {
        app.drives.inject_shot_fake(Scene::Running);
        app.prefs.vault.lock_test_mode = true;
    }
}

/// Drive Sync shots, in tour order. None of them is taken in the App Store edition.
pub(super) fn list() -> Vec<ShotSpec> {
    let vault = Nav::Vault;
    vec![
        shot("sync-drives", vault, drives, 2, false),
        shot("sync-key", vault, key, 2, false),
        shot("sync-editor", vault, editor, 2, false),
        shot("sync-preview", vault, preview, 2, false),
        shot("sync-report", vault, report, 2, false),
        sized(shot("sync-min", vault, drives, 2, false), 880.0, 600.0),
        shot("sync-review", vault, review, 2, false),
        shot("settings-drive-sync", Nav::Settings, settings, 2, false),
    ]
}
