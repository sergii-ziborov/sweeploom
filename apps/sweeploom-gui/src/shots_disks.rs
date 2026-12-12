//! Shots of the Disks screen (section 12 of the Disks spec). Owner: D3.
//!
//! View shots use real data unless `SWEEPLOOM_SHOTS_FAKE=disks` is set. Shots that need a
//! particular machine (the hard disk, free space, every dialog state) need the token and set
//! `picks.skip` without it. Setup replaces the Disks screen by the fake one (fake backend and
//! fake runner over one layout), so no shot ever reads or changes a real disk through a dialog.

use eframe::egui;
use sweeploom_disks::fake_data::{c_id, d_id};
use sweeploom_disks::{OpClass, Phase};

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::disks::{DisksScreen, DisksView, Selection};
use crate::nav::Nav;

/// Open the Disks screen on `view`. Without the fake token a shot that `needs` it is skipped.
fn open(app: &mut SweepLoomApp, picks: &mut TourPicks, view: DisksView, needs: bool) -> bool {
    if needs && !picks.fake.disks {
        picks.skip = true;
        return false;
    }
    if picks.fake.disks {
        app.disks = DisksScreen::fake();
    }
    app.nav = Nav::Disks;
    app.disks.view = view;
    true
}

/// A finished fake scan of C:, when the tour asked for fake disks.
fn fake_scan(app: &mut SweepLoomApp, picks: &TourPicks) {
    if picks.fake.disks {
        app.inventory = sweeploom_disks::fake_tree::report('C');
        app.inventory_at = Some(crate::scan_history::now_ms());
        app.disks.volume = Some(c_id());
        app.disks.ui.fake_home = Some(std::path::PathBuf::from("C:\\Users\\me"));
    }
}

/// The partition of volume `letter` on the fake machine.
fn partition(app: &SweepLoomApp, letter: char) -> Option<Selection> {
    let snapshot = app.disks.data.snapshot()?;
    snapshot.disks.iter().find_map(|disk| {
        let part = disk.partitions.iter().find(|part| {
            part.volume
                .as_ref()
                .is_some_and(|v| v.letters.contains(&letter))
        })?;
        Some(Selection::Partition {
            disk: disk.id.clone(),
            extent: part.extent,
        })
    })
}

/// The first unallocated gap on the fake machine.
fn free_gap(app: &SweepLoomApp) -> Option<Selection> {
    let snapshot = app.disks.data.snapshot()?;
    snapshot.disks.iter().find_map(|disk| {
        let extent = *disk.free.first()?;
        Some(Selection::Free {
            disk: disk.id.clone(),
            extent,
        })
    })
}

fn drives(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, DisksView::Drives, false);
}

fn drives_hdd(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::Drives, true) {
        app.disks.selection = partition(app, 'E');
    }
}

fn drives_free(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::Drives, true) {
        app.disks.selection = free_gap(app);
    }
}

fn space(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::SpaceMap, false) {
        fake_scan(app, picks);
    }
}

fn space_zoom(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::SpaceMap, false) {
        fake_scan(app, picks);
        let zoom = if picks.fake.disks {
            std::path::PathBuf::from("C:\\Users\\me")
        } else {
            app.locations.home.clone()
        };
        app.disks.ui.zoom_to(zoom);
    }
}

/// Index of the first placed file in many fragments on the volume of `letter`.
fn fragmented_file(app: &SweepLoomApp, letter: char) -> Option<usize> {
    let snapshot = app.disks.data.snapshot()?;
    let volume = snapshot
        .disks
        .iter()
        .flat_map(|disk| &disk.partitions)
        .filter_map(|part| part.volume.as_ref())
        .find(|volume| volume.letters.contains(&letter))?;
    let map = app.disks.data.map(&volume.id)?;
    map.files.iter().position(|file| file.fragments > 8)
}

fn layout_hdd(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::Layout, true) {
        fake_scan(app, picks);
        app.disks.volume = Some(d_id());
        if let Some(file) = fragmented_file(app, 'D') {
            app.disks.ui.pulse_file(file);
        }
    }
}

fn layout_ssd(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, DisksView::Layout, true) {
        fake_scan(app, picks);
        app.disks.volume = Some(c_id());
    }
}

fn health(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, DisksView::Health, true);
}

/// Open the dialog of `class` on the volume of `letter` (or the free gap) with `token` typed.
fn dialog(
    app: &mut SweepLoomApp,
    picks: &mut TourPicks,
    (class, letter, token): (OpClass, Option<char>, &str),
) {
    if !open(app, picks, DisksView::Drives, true) {
        return;
    }
    let selection = match letter {
        Some(letter) => partition(app, letter),
        None => free_gap(app),
    };
    let Some(selection) = selection else {
        picks.skip = true;
        return;
    };
    app.disks.selection = Some(selection.clone());
    app.disks.ui.queue_dialog(class, selection, token);
}

macro_rules! dialog_shot {
    ($name:ident, $class:expr, $letter:expr, $token:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
            dialog(app, picks, ($class, $letter, $token));
        }
    };
}
dialog_shot!(op_delete, OpClass::Delete, Some('E'), "E");
dialog_shot!(op_delete_ready, OpClass::Delete, Some('E'), "E:");
dialog_shot!(op_format, OpClass::Format, Some('E'), "");
dialog_shot!(op_extend_blocked, OpClass::Extend, Some('C'), "");
dialog_shot!(op_new, OpClass::NewVolume, None, "");
dialog_shot!(op_blocked, OpClass::Format, Some('C'), "");

fn op_resize(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    dialog(app, picks, (OpClass::Shrink, Some('D'), ""));
    // The exact limits come from an Analyze run: hand the dialog a fake one.
    let disk = app
        .disks
        .data
        .snapshot()
        .and_then(|snapshot| snapshot.disks.get(1).cloned());
    if let Some(disk) = disk {
        let now = sweeploom_disks::fingerprint::of_disk(&disk);
        let analysis = sweeploom_disks::fake_data::analysis(&disk, &now);
        app.disks.data.store_analysis(analysis);
    }
}

fn op_running(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    dialog(app, picks, (OpClass::Delete, Some('E'), "E:"));
    app.disks.ui.queue_running(Phase::Run);
}

fn op_done(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !open(app, picks, DisksView::Drives, true) {
        return;
    }
    app.disks = DisksScreen::shot_after_delete('E');
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Drives;
    app.disks.ui.queue_done();
}

/// Disks shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let disks = Nav::Disks;
    let min = |spec: ShotSpec| sized(spec, 880.0, 600.0);
    vec![
        shot("disks-drives", disks, drives, 3, true),
        shot("disks-drives-hdd", disks, drives_hdd, 3, false),
        shot("disks-drives-free", disks, drives_free, 3, false),
        min(shot("disks-drives-min", disks, drives, 3, true)),
        shot("disks-space", disks, space, 4, true),
        shot("disks-space-zoom", disks, space_zoom, 4, true),
        min(shot("disks-space-min", disks, space, 4, true)),
        shot("disks-layout-hdd", disks, layout_hdd, 4, false),
        shot("disks-layout-ssd", disks, layout_ssd, 4, false),
        min(shot("disks-layout-min", disks, layout_hdd, 4, false)),
        shot("disks-health", disks, health, 3, false),
        min(shot("disks-health-min", disks, health, 3, false)),
        shot("disks-op-delete", disks, op_delete, 3, false),
        shot("disks-op-delete-ready", disks, op_delete_ready, 3, false),
        shot("disks-op-format", disks, op_format, 3, false),
        shot("disks-op-resize", disks, op_resize, 3, false),
        shot(
            "disks-op-extend-blocked",
            disks,
            op_extend_blocked,
            3,
            false,
        ),
        shot("disks-op-new", disks, op_new, 3, false),
        shot("disks-op-blocked", disks, op_blocked, 3, false),
        shot("disks-op-running", disks, op_running, 3, false),
        shot("disks-op-done", disks, op_done, 3, false),
        min(shot("disks-op-min", disks, op_delete, 3, false)),
        shot("disks-store", disks, drives, 3, true),
    ]
}
