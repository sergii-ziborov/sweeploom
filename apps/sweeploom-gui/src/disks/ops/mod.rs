//! Operations on disks: dialogs, confirm flow, progress and the log. Owner: D2.
//!
//! A button calls [`request`], which opens the dialog on a plan built from the current
//! snapshot (refused classes open straight in the Blocked state with every check). The
//! form rebuilds the plan each frame; confirm re-reads the layout, logs, and starts the
//! runner; [`poll`] applies its events. The GUI never starts a real runner from tests or
//! shots: they use the fake runner.

use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_disks::{Allow, DiskId, Extent, OpClass, OpEvent, OpRunner, safety};

use super::Selection;
use crate::app::SweepLoomApp;

mod confirm;
mod dialog;
mod forms;
mod forms_more;
#[cfg(debug_assertions)]
mod inject;
mod log;
mod parts;
mod progress;
mod state;
#[cfg(test)]
mod tests;

use state::{Dialog, Stage};

/// How long the changed segment flashes after an operation.
const FLASH: Duration = Duration::from_millis(1200);

/// Operation state: the runner, the open dialog and the running operation.
pub(crate) struct Ops {
    runner: Box<dyn OpRunner>,
    /// The open dialog, with its run once confirmed.
    dialog: Option<Dialog>,
    /// The extent an operation just changed, and when.
    flash: Option<(Extent, Instant)>,
    /// The id of an operation that ended without a result, until dismissed.
    unfinished: Option<String>,
    /// The log was read for an unfinished operation.
    log_read: bool,
}

impl Ops {
    /// The real runner (the elevated helper on Windows).
    pub(crate) fn new() -> Self {
        Self::with_runner(sweeploom_disks::runner())
    }

    /// An explicit runner. Shots and tests pass the fake runner of `sweeploom_disks::fake::pair`.
    pub(crate) fn with_runner(runner: Box<dyn OpRunner>) -> Self {
        Self {
            runner,
            dialog: None,
            flash: None,
            unfinished: None,
            log_read: false,
        }
    }

    /// The fake runner, on its own layout.
    pub(crate) fn for_tests() -> Self {
        Self::with_runner(Box::new(sweeploom_disks::fake::pair().1))
    }
}

/// Whether `class` is refused outright on `selection`, with every check for the list.
fn refusal(
    app: &SweepLoomApp,
    class: OpClass,
    selection: &Selection,
) -> Option<(sweeploom_disks::Block, Vec<sweeploom_disks::Check>)> {
    let snap = app.disks.data.snapshot()?;
    let spot = forms::spot(snap, selection)?;
    let analysis = app.disks.data.analysis(selection.disk());
    let allowed = |class| safety::allowed(class, &spot, &snap.host, analysis);
    let block = match (class, allowed(class)) {
        (OpClass::Shrink | OpClass::Extend, Allow::No(block)) => {
            let other = if class == OpClass::Shrink {
                OpClass::Extend
            } else {
                OpClass::Shrink
            };
            // One Resize dialog serves both: refused only when neither way is allowed.
            matches!(allowed(other), Allow::No(_)).then_some(block)?
        }
        (_, Allow::No(block)) => block,
        _ => return None,
    };
    Some((block, safety::checks(class, &spot, &snap.host)))
}

/// A button was pressed: build the plan and open the dialog.
pub(crate) fn request(app: &mut SweepLoomApp, class: OpClass, selection: &Selection) {
    if busy(app) {
        return;
    }
    let Some(snap) = app.disks.data.snapshot() else {
        return;
    };
    let analysis = app.disks.data.analysis(selection.disk());
    let form = forms::Form::new(class, snap, selection, analysis);
    let refused = refusal(app, class, selection);
    let missing = || sweeploom_disks::Block {
        rule: sweeploom_disks::Rule::LayoutChanged,
        text: "This is no longer on the disk. The layout was read again.".to_owned(),
    };
    let mut dialog = Dialog {
        class,
        selection: selection.clone(),
        disk: selection.disk().clone(),
        form,
        token: String::new(),
        plan: Err(missing()),
        stage: Stage::Form,
        checks: Vec::new(),
        run: None,
    };
    if let Some((block, checks)) = refused {
        dialog.stage = Stage::Blocked(block);
        dialog.checks = checks;
    } else if app
        .disks
        .data
        .snapshot()
        .and_then(|s| forms::spot(s, selection))
        .is_none()
    {
        dialog.stage = Stage::Blocked(missing());
    }
    app.disks.ops.dialog = Some(dialog);
    confirm::replan(app);
}

/// Start the one-UAC Analyze run for a disk.
pub(crate) fn analyze(app: &mut SweepLoomApp, disk: &DiskId) {
    request(app, OpClass::Analyze, &Selection::Disk(disk.clone()));
}

/// Draw the dialog over the page.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    if app.disks.ops.dialog.is_none() {
        return;
    }
    confirm::replan(app);
    let snap = app.disks.data.snapshot();
    let Some(dialog) = app.disks.ops.dialog.as_mut() else {
        return;
    };
    match dialog::show(ctx, dialog, snap) {
        dialog::Action::None => {}
        dialog::Action::Close => {
            if dialog.closable() {
                app.disks.ops.dialog = None;
            }
        }
        dialog::Action::Confirm => confirm::confirm(app),
        dialog::Action::Cancel => {
            if let Some(run) = dialog.run.as_mut()
                && run.cancellable
                && let Some(handle) = &run.handle
            {
                let _ = handle.cancel.send(());
                run.cancel_sent = true;
                run.note("Stopping");
            }
        }
    }
}

/// Drain runner events.
pub(crate) fn poll(app: &mut SweepLoomApp, ctx: &egui::Context) {
    if !app.disks.ops.log_read {
        app.disks.ops.log_read = true;
        app.disks.ops.unfinished = log::unfinished(&app.locations.app_data);
        if app.disks.ops.unfinished.is_some() {
            app.disks.data.want_snapshot();
        }
    }
    if app
        .disks
        .ops
        .flash
        .is_some_and(|(_, at)| at.elapsed() > FLASH)
    {
        app.disks.ops.flash = None;
    }
    let (events, gone) = match app
        .disks
        .ops
        .dialog
        .as_ref()
        .and_then(|d| d.run.as_ref())
        .and_then(|r| r.handle.as_ref())
    {
        Some(handle) => {
            let events: Vec<OpEvent> = handle.events.try_iter().collect();
            let gone = events.is_empty()
                && matches!(
                    handle.events.try_recv(),
                    Err(crossbeam_channel::TryRecvError::Disconnected)
                );
            (events, gone)
        }
        None => (Vec::new(), false),
    };
    for event in events {
        confirm::apply(app, event);
    }
    if gone && busy(app) {
        confirm::apply(
            app,
            OpEvent::Lost("The helper stopped answering. The layout was read again.".to_owned()),
        );
    }
    if busy(app) || app.disks.ops.flash.is_some() {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// A dialog is up.
pub(crate) fn is_open(app: &SweepLoomApp) -> bool {
    app.disks.ops.dialog.is_some()
}

/// An operation is running.
pub(crate) fn busy(app: &SweepLoomApp) -> bool {
    app.disks
        .ops
        .dialog
        .as_ref()
        .is_some_and(|d| d.stage.running())
}

/// "The last disk operation ended without a result", until dismissed.
pub(crate) fn notice(app: &SweepLoomApp) -> Option<String> {
    app.disks
        .ops
        .unfinished
        .as_ref()
        .map(|_| log::UNFINISHED.to_owned())
}

/// The user dismissed the notice: it does not come back on the next launch.
pub(crate) fn dismiss_notice(app: &mut SweepLoomApp) {
    if let Some(id) = app.disks.ops.unfinished.take() {
        log::seen(&app.locations.app_data, &id);
    }
}

/// The extent the last operation changed, while it should flash (1.2 s).
pub(crate) fn flash(app: &SweepLoomApp) -> Option<Extent> {
    app.disks
        .ops
        .flash
        .filter(|(_, at)| at.elapsed() <= FLASH)
        .map(|(extent, _)| extent)
}

/// The log file, for the toolbar's `[Log]` button.
pub(crate) fn log_path(app: &SweepLoomApp) -> std::path::PathBuf {
    log::path(&app.locations.app_data)
}

/// Window closing. A cancellable operation is asked to stop; any other keeps running in
/// the helper, and the log's `run` entry without `done` raises the notice next launch.
pub(crate) fn on_exit(app: &mut SweepLoomApp) {
    if let Some(run) = app.disks.ops.dialog.as_mut().and_then(|d| d.run.as_mut())
        && run.cancellable
        && let Some(handle) = &run.handle
    {
        let _ = handle.cancel.send(());
    }
}

// The shot tour (D3, `shots_disks.rs`) reaches dialog states through these.
#[cfg(debug_assertions)]
#[allow(unused_imports)]
pub(crate) use inject::{Inject, inject};
