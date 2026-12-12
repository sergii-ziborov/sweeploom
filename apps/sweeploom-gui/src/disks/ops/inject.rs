//! Dialog states the shot tour can reach without running anything.

use sweeploom_disks::{OpClass, Phase};

use super::state::{Run, Stage};
use super::{Selection, confirm, request};
use crate::app::SweepLoomApp;

/// Dialog states the shot tour can reach without running anything.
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

/// Put the dialog into a state for a shot. `Running` and `Done` act on the open dialog;
/// `Done` also applies the plan to the fake machine through the fake runner, so the page
/// behind shows the result.
pub(crate) fn inject(app: &mut SweepLoomApp, what: Inject) {
    match what {
        Inject::Dialog {
            class,
            selection,
            token,
        } => {
            request(app, class, &selection);
            if let Some(dialog) = app.disks.ops.dialog.as_mut() {
                dialog.token = token;
            }
            confirm::replan(app);
        }
        Inject::Running(phase) => {
            let Some(dialog) = app.disks.ops.dialog.as_mut() else {
                return;
            };
            let cancellable = dialog.plan.as_ref().is_ok_and(|p| p.cancellable);
            let mut run = Run::new(sweeploom_disks::protocol::new_id(), None, cancellable);
            for step in confirm::steps_before(phase) {
                run.note(step);
            }
            if let Ok(plan) = &dialog.plan {
                run.note(sweeploom_disks::protocol::op_name(&plan.op));
            }
            run.phase = Some(phase);
            dialog.run = Some(run);
            dialog.stage = Stage::Running;
        }
        Inject::Done => confirm::run_to_end(app),
    }
}
