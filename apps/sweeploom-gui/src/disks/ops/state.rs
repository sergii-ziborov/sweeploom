//! State of the operation dialog: the stage, the form, the plan and the running operation.

use std::time::Instant;

use sweeploom_disks::{Block, Check, DiskId, OpClass, OpHandle, Phase, Plan};

use super::forms::Form;
use crate::disks::Selection;

/// Where the dialog is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stage {
    /// Filling the form and confirming (the same page).
    Form,
    /// The plan was refused: the checks and a Close button.
    Blocked(Block),
    /// Windows is asking for permission.
    Waiting,
    /// The helper is working.
    Running,
    /// Finished well.
    Done(String),
    /// Finished badly. `after_run` says whether the Run phase had started.
    Failed {
        /// What went wrong.
        text: String,
        /// The Run phase had started, so the layout may have changed.
        after_run: bool,
    },
    /// The permission prompt was cancelled.
    Declined,
}

impl Stage {
    /// The operation is under way.
    pub(crate) const fn running(&self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }

    /// Nothing more will happen: only Close is left.
    pub(crate) const fn finished(&self) -> bool {
        matches!(
            self,
            Self::Done(_) | Self::Failed { .. } | Self::Declined | Self::Blocked(_)
        )
    }
}

/// A running (or finished) operation.
pub(crate) struct Run {
    /// Request id, for the log.
    pub(crate) id: String,
    /// Events and cancel; `None` once the operation ended.
    pub(crate) handle: Option<OpHandle>,
    /// The phase now.
    pub(crate) phase: Option<Phase>,
    /// Percent and text of the last progress event.
    pub(crate) progress: Option<(Option<f32>, String)>,
    /// Log lines with their clock time.
    pub(crate) log: Vec<(String, String)>,
    /// When the confirm button was pressed.
    pub(crate) started: Instant,
    /// Seconds the operation took, once it ended.
    pub(crate) took: Option<f32>,
    /// The operation can stop safely.
    pub(crate) cancellable: bool,
    /// Cancel was sent.
    pub(crate) cancel_sent: bool,
}

impl Run {
    /// A run that has just been started.
    pub(crate) fn new(id: String, handle: Option<OpHandle>, cancellable: bool) -> Self {
        Self {
            id,
            handle,
            phase: None,
            progress: None,
            log: Vec::new(),
            started: Instant::now(),
            took: None,
            cancellable,
            cancel_sent: false,
        }
    }

    /// Seconds since the start, frozen when it ended.
    pub(crate) fn elapsed(&self) -> f32 {
        self.took
            .unwrap_or_else(|| self.started.elapsed().as_secs_f32())
    }

    /// The operation ended: drop the channels and freeze the clock.
    pub(crate) fn end(&mut self) {
        self.handle = None;
        self.took = Some(self.started.elapsed().as_secs_f32());
    }

    /// The Run phase has started.
    pub(crate) fn past_run(&self) -> bool {
        matches!(self.phase, Some(Phase::Run | Phase::Verify))
    }

    /// Keep a log line with the time of day.
    pub(crate) fn note(&mut self, text: impl Into<String>) {
        let time = clock();
        self.log.push((time, text.into()));
        if self.log.len() > 400 {
            self.log.remove(0);
        }
    }
}

/// `14:02:11` in UTC, enough to order lines; the log file keeps exact times.
fn clock() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, day / 60 % 60, day % 60)
}

/// The open dialog.
pub(crate) struct Dialog {
    /// The button that opened it.
    pub(crate) class: OpClass,
    /// What it acts on.
    pub(crate) selection: Selection,
    /// The disk it acts on.
    pub(crate) disk: DiskId,
    /// The form's values.
    pub(crate) form: Form,
    /// Text typed in the confirm box.
    pub(crate) token: String,
    /// The plan for the current form values, rebuilt every frame.
    pub(crate) plan: Result<Plan, Block>,
    /// Where the dialog is.
    pub(crate) stage: Stage,
    /// The safety checks of a refused operation, shown under the refusal.
    pub(crate) checks: Vec<Check>,
    /// The operation, once confirmed.
    pub(crate) run: Option<Run>,
}

impl Dialog {
    /// The plan can run: no refusal, no failing check, token typed.
    pub(crate) fn confirmable(&self) -> bool {
        self.stage == Stage::Form
            && self
                .plan
                .as_ref()
                .is_ok_and(|plan| sweeploom_disks::plan::confirmable(plan, &self.token))
    }

    /// Esc and the close button may close the dialog now.
    pub(crate) fn closable(&self) -> bool {
        !self.stage.running()
    }
}
