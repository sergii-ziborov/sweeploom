//! Shots of the tray panel (I.3). Owner: package C.
//!
//! The panel normally lives in its own window, which a GL read-back of the main window cannot
//! see, so the setup turns on `set_embed_viewports`: the panel then draws as a window centred over
//! the main window. Its input is a fixed fixture, so the shots need no fake-data token and never
//! read the vault, the drives or the tray. The panel closes itself after a few seconds, which
//! leaves embedded mode again for the shots that follow.

use std::time::{Duration, Instant};

use eframe::egui;

use super::{ShotSpec, TourPicks, shot};
use crate::app::SweepLoomApp;
use crate::drives::{DriveId, DriveRow, RowState};
use crate::nav::Nav;
use crate::screens::VaultStatus;
use crate::tray_panel::{PanelInput, nav_list};

/// How long a shot panel stays open: longer than the settle time plus the screenshot round trip.
const OPEN_FOR: Duration = Duration::from_secs(9);

fn drive(id: &str, name: &str, state: RowState, armed: bool) -> DriveRow {
    DriveRow {
        id: DriveId(id.to_owned()),
        name: name.to_owned(),
        letter: None,
        present: true,
        sure: true,
        state,
        armed,
        attention: false,
        ask: None,
    }
}

/// The panel as the spec's I.3 table describes: Backup-64 syncing at 42% and the armed KEY, with
/// Watch live and the vault unlocked, or the quiet locked variant without a meter line.
fn fixture(locked: bool) -> PanelInput {
    let vault = if locked {
        VaultStatus::Locked
    } else {
        VaultStatus::Unlocked {
            locks_in: Some(Duration::from_secs(28 * 60)),
        }
    };
    PanelInput {
        live: !locked,
        meter_line: (!locked).then(|| "CPU 12% · RAM 9.4 GB · Watch: 2 new".to_owned()),
        hidden: false,
        vault,
        fill: true,
        fill_key: "Ctrl+Alt+P".to_owned(),
        sync: true,
        drives: vec![
            drive(
                "d-backup",
                "Backup-64",
                RowState::Running { pct: 42 },
                false,
            ),
            drive("d-key", "KEY", RowState::Idle { last: None }, true),
        ],
        nav: nav_list(),
    }
}

fn open(app: &mut SweepLoomApp, ctx: &egui::Context, locked: bool) {
    ctx.set_embed_viewports(true);
    app.tray_panel
        .open_for_shot(fixture(locked), Instant::now() + OPEN_FOR);
}

fn panel(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    open(app, ctx, false);
}

fn panel_locked(app: &mut SweepLoomApp, ctx: &egui::Context, _: &mut TourPicks) {
    open(app, ctx, true);
}

/// The tray panel shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    vec![
        shot("tray-panel", Nav::Overview, panel, 3, false),
        shot("tray-panel-locked", Nav::Overview, panel_locked, 3, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_shots_exist_and_stay_out_of_the_store_build() {
        let names: Vec<_> = list().iter().map(|spec| (spec.name, spec.store)).collect();
        assert_eq!(names, [("tray-panel", false), ("tray-panel-locked", false)]);
    }

    #[test]
    fn the_locked_fixture_has_no_meter_line_and_the_normal_one_has_it() {
        assert!(fixture(true).meter_line.is_none() && !fixture(true).live);
        assert!(fixture(false).meter_line.is_some() && fixture(false).live);
        assert_eq!(fixture(false).drives.len(), 2);
    }
}
