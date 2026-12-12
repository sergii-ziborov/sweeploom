//! Worker jobs of the Vault screen. Argon2, the Hello prompt, import and every disk read or write
//! run on a `sweeploom-vault` thread; the UI thread only starts a job and applies its result.
//! A job carries secrets only inside `Zeroizing`, and a result never carries one except the value a
//! person asked to reveal or copy.

use std::collections::VecDeque;

use crossbeam_channel::{Receiver, TryRecvError};
use eframe::egui;

use super::api::Fail;
use super::state::VaultScreen;

#[path = "vault_job_types.rs"]
mod types;

#[path = "vault_run.rs"]
mod run;

pub(super) use types::{Done, Job};

struct Running {
    unlocking: bool,
    rx: Receiver<Done>,
}

/// The job on a thread and the jobs waiting for it.
#[derive(Default)]
pub(super) struct Runner {
    running: Option<Running>,
    queue: VecDeque<Job>,
}

impl Runner {
    /// A job is running or waiting.
    pub(super) fn busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }

    /// The running or next job opens the vault.
    pub(super) fn unlocking(&self) -> bool {
        self.running.as_ref().is_some_and(|run| run.unlocking)
            || self.queue.iter().any(Job::unlocks)
    }

    /// Queue a job. A list refresh already waiting is not queued twice.
    pub(super) fn push(&mut self, job: Job) {
        let again = matches!(job, Job::Summaries { .. } | Job::Load)
            && self
                .queue
                .iter()
                .any(|queued| std::mem::discriminant(queued) == std::mem::discriminant(&job));
        if !again {
            self.queue.push_back(job);
        }
    }
}

impl VaultScreen {
    /// Queue `job` and start it when the thread is free.
    pub(super) fn run(&mut self, ctx: &egui::Context, job: Job) {
        self.runner.push(job);
        self.pump(ctx);
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if self.runner.running.is_some() {
            return;
        }
        let Some(job) = self.runner.queue.pop_front() else {
            return;
        };
        let unlocking = job.unlocks();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let api = self.api.clone();
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("sweeploom-vault".into())
            .spawn(move || {
                let _ = tx.send(run::execute(api.as_ref(), job));
                repaint.request_repaint();
            });
        match spawned {
            Ok(_) => self.runner.running = Some(Running { unlocking, rx }),
            Err(_) => self.error = Some("Could not start the vault task.".to_owned()),
        }
    }

    /// Apply finished work and start what waits. True while a job runs.
    pub(super) fn poll(&mut self, ctx: &egui::Context) -> bool {
        let finished = match self.runner.running.as_ref().map(|run| run.rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => None,
            Some(Ok(done)) => Some(done),
            Some(Err(TryRecvError::Disconnected)) => Some(Done::Failed {
                label: "other",
                fail: Fail::other("The vault task stopped before it finished."),
            }),
        };
        if let Some(done) = finished {
            self.runner.running = None;
            self.apply(ctx, done);
        }
        self.pump(ctx);
        self.runner.running.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_list_refresh_is_not_queued_twice() {
        let mut runner = Runner::default();
        runner.push(Job::Summaries { old_days: 365 });
        runner.push(Job::Summaries { old_days: 365 });
        runner.push(Job::PurgeOld);
        assert_eq!(runner.queue.len(), 2);
        assert!(runner.busy() && !runner.unlocking());
    }

    #[test]
    fn an_unlock_in_the_queue_counts_as_unlocking() {
        let mut runner = Runner::default();
        runner.push(Job::Hello {
            folder: PathBuf::from("x"),
            idle: None,
        });
        assert!(runner.unlocking());
    }
}
