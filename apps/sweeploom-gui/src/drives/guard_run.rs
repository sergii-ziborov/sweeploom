//! The run half of the guard: one run at a time across all drives, in arrival order (B.5).

use std::time::{Instant, SystemTime};

use super::DriveId;
use super::autostart_rule::{StartDecision, StartInputs, may_start};
use super::guard::{Guard, Out};
use super::state::{Run, RunRequest, RunStatus};

/// A run waiting for its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Queued {
    pub drive: DriveId,
    /// Started by an arrival (false: Sync now).
    pub auto: bool,
}

impl Guard {
    fn index_of(&self, id: &DriveId) -> Option<usize> {
        self.cfg.drives.iter().position(|key| key.id == *id)
    }

    fn start_inputs(&self, index: usize, auto: bool, now: Instant) -> StartInputs {
        let key = &self.cfg.drives[index];
        let state = &self.states[index];
        StartInputs {
            manual: !auto,
            master: self.cfg.settings.auto_start,
            drive_auto: key.auto_start,
            has_jobs: key.has_jobs,
            identified: state.identified(),
            volume_locked: false,
            session_locked: self.session_locked,
            ran_this_arrival: state.ran_this_arrival,
            reinsert_after_done: false,
            other_running: self.running.is_some(),
            volume_busy: state
                .guid
                .as_ref()
                .is_some_and(|guid| self.busy.contains(guid)),
            now,
            not_before: state.not_before,
        }
    }

    /// Start the first queued run that may start. An auto run that waits (Windows is locked)
    /// does not hold up a manual one behind it.
    pub(super) fn try_start(&mut self, now: Instant) {
        let mut at = 0;
        while self.running.is_none() && at < self.queue.len() {
            let queued = self.queue[at].clone();
            let Some(index) = self.index_of(&queued.drive) else {
                self.queue.remove(at);
                continue;
            };
            match may_start(&self.start_inputs(index, queued.auto, now)) {
                StartDecision::Start => {
                    self.queue.remove(at);
                    self.start(index, queued.auto);
                }
                StartDecision::Wait(_) => at += 1,
                StartDecision::Never(_) => {
                    self.queue.remove(at);
                    if self.states[index].run == Run::Queued {
                        self.states[index].run = Run::Idle;
                    }
                    self.push(Out::Changed);
                }
            }
        }
    }

    fn start(&mut self, index: usize, auto: bool) {
        let name = self.cfg.drives[index].name.clone();
        let state = &mut self.states[index];
        let (Some(guid), Some(ident)) = (state.guid.clone(), state.ident.clone()) else {
            return;
        };
        state.run = Run::Running(0);
        state.ran_this_arrival |= auto;
        self.running = Some(self.cfg.drives[index].id.clone());
        let request = RunRequest {
            drive: self.cfg.drives[index].id.clone(),
            guid_path: guid,
            ident,
            auto,
        };
        self.push(Out::Run(request));
        self.log(format!(
            "{name}: run start ({})",
            if auto { "auto" } else { "manual" }
        ));
        self.push(Out::Changed);
    }

    /// "Sync now": one drive (moved to the front of the queue) or every connected drive.
    pub(crate) fn sync_now(&mut self, id: Option<&DriveId>, now: Instant) {
        let targets: Vec<usize> = match id {
            Some(id) => self.index_of(id).into_iter().collect(),
            None => (0..self.states.len()).collect(),
        };
        for index in targets.into_iter().rev() {
            let state = &self.states[index];
            let busy = matches!(state.run, Run::Running(_));
            if !state.identified() || busy || !self.cfg.drives[index].has_jobs {
                continue;
            }
            let drive = self.cfg.drives[index].id.clone();
            self.queue.retain(|queued| queued.drive != drive);
            self.queue.push_front(Queued { drive, auto: false });
            self.states[index].run = Run::Queued;
        }
        self.try_start(now);
        self.push(Out::Changed);
    }

    /// The worker reports progress or the end of a run.
    pub(crate) fn run_status(&mut self, id: &DriveId, status: RunStatus, now: Instant) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let state = &mut self.states[index];
        match status {
            RunStatus::Running(pct) => {
                state.run = Run::Running(pct);
                self.running.get_or_insert_with(|| id.clone());
            }
            RunStatus::NeedsReview => {
                state.run = Run::NeedsReview;
                self.release(id);
            }
            RunStatus::Failed => {
                state.run = Run::Failed;
                (state.last, state.last_done) = (Some(SystemTime::now()), false);
                self.release(id);
            }
            RunStatus::Finished { done } => {
                state.run = Run::Idle;
                (state.last, state.last_done) = (Some(SystemTime::now()), done);
                self.release(id);
            }
        }
        self.try_start(now);
        self.push(Out::Changed);
    }

    fn release(&mut self, id: &DriveId) {
        if self.running.as_ref() == Some(id) {
            self.running = None;
        }
    }

    /// A pin sync (or another writer) holds a volume; no run starts on it meanwhile.
    pub(crate) fn set_busy(&mut self, guid: &str, on: bool, now: Instant) {
        if on {
            self.busy.insert(guid.to_owned());
        } else if self.busy.remove(guid) {
            self.try_start(now);
        }
    }
}
