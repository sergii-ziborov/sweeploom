//! The ghost row (package R2): shown above a table when the selected thing
//! did not exist at the shown moment.

use std::time::SystemTime;

use eframe::egui;
use sweeploom_rewind::Subject;

use crate::app::SweepLoomApp;

/// What the user did on a ghost row.
#[allow(dead_code)]
pub(crate) enum GhostAct {
    /// Jump to the time the subject first existed.
    Jump(SystemTime),
}

/// Draw the row for `subject`, named `name`. Nothing until R2.
#[allow(dead_code)]
pub(crate) fn ghost_row(
    _ui: &mut egui::Ui,
    _app: &SweepLoomApp,
    _subject: &Subject,
    _name: &str,
) -> Option<GhostAct> {
    None
}
