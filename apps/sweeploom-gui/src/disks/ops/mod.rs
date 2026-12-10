//! Operations on disks: dialogs, confirm flow, progress and the log. Owner: D2.
//!
//! **Stub.** The entry points are final; their bodies do nothing until D2 lands. The GUI
//! never starts a runner from tests or shots: they use the fake runner.

use eframe::egui;
#[cfg(debug_assertions)]
use sweeploom_disks::Phase;
use sweeploom_disks::{DiskId, OpClass, OpRunner};

use super::Selection;
use crate::app::SweepLoomApp;

/// Operation state: the runner, the open dialog and the running operation.
pub(crate) struct Ops {
    runner: Box<dyn OpRunner>,
}

impl Ops {
    /// The real runner (the elevated helper on Windows).
    pub(crate) fn new() -> Self {
        Self::with_runner(sweeploom_disks::runner())
    }

    /// An explicit runner. Shots and tests pass the fake runner of `sweeploom_disks::fake::pair`.
    pub(crate) fn with_runner(runner: Box<dyn OpRunner>) -> Self {
        Self { runner }
    }

    /// The fake runner, on its own layout.
    pub(crate) fn for_tests() -> Self {
        Self::with_runner(Box::new(sweeploom_disks::fake::pair().1))
    }
}

/// A button was pressed: build the plan and open the dialog.
pub(crate) fn request(_app: &mut SweepLoomApp, _class: OpClass, _selection: &Selection) {}

/// Start the one-UAC Analyze run for a disk.
pub(crate) fn analyze(_app: &mut SweepLoomApp, _disk: &DiskId) {}

/// Draw the dialog over the page.
pub(crate) fn show(_ctx: &egui::Context, _app: &mut SweepLoomApp) {}

/// Drain runner events.
pub(crate) fn poll(_app: &mut SweepLoomApp, _ctx: &egui::Context) {}

/// A dialog is up.
pub(crate) fn is_open(_app: &SweepLoomApp) -> bool {
    false
}

/// An operation is running.
pub(crate) fn busy(_app: &SweepLoomApp) -> bool {
    false
}

/// "The last disk operation ended without a result", until dismissed.
pub(crate) fn notice(_app: &SweepLoomApp) -> Option<String> {
    None
}

/// Window closing.
pub(crate) fn on_exit(_app: &mut SweepLoomApp) {}

/// Dialog states the shot tour can reach without running anything.
#[cfg(debug_assertions)]
pub(crate) enum Inject {
    /// An open dialog with a token typed.
    Dialog {
        /// The operation.
        class: OpClass,
        /// What it acts on.
        selection: Selection,
        /// Text typed in the confirm box.
        token: String,
    },
    /// The running state in a phase.
    Running(Phase),
    /// The finished state.
    Done,
}

/// Put the dialog into a state for a shot.
#[cfg(debug_assertions)]
pub(crate) fn inject(_app: &mut SweepLoomApp, _what: Inject) {}
