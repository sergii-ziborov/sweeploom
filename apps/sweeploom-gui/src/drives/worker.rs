//! The drives worker: plans and runs jobs, lists volumes for "Add drive", writes the marker and
//! prunes archives (B.4, B.6, B.7). One command at a time, each on a `sweeploom-drive-sync` thread
//! that checks `cancel` and never touches egui except `request_repaint`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use sweeploom_drivesync::{Job, Plan, Progress, RunReport, StripReport, VaultCheck};

#[path = "worker_fs.rs"]
mod fs;
#[path = "worker_run.rs"]
mod run;
#[path = "worker_volumes.rs"]
mod volumes;

#[cfg(test)]
pub(super) use fs::{prepare_vault, strip_copies};
pub(super) use run::{Rate, Running};
#[cfg(test)]
pub(super) use run::{due, message};
pub(super) use volumes::{Added, VolumeChoice};

/// Checks the vault file before a vault job copies it.
pub(super) type VaultHook = Arc<dyn Fn(&[u8]) -> Result<VaultCheck, String> + Send + Sync>;

/// How one drive is addressed: its GUID path, folder and file system.
#[derive(Clone, Debug)]
pub(super) struct Target {
    /// `\\?\Volume{GUID}\` (this PC only).
    pub guid: String,
    /// The folder that holds the job targets.
    pub root_dir: String,
    /// File system name from the drive's key.
    pub fs: String,
    /// The vault file, for a vault job.
    pub vault: Option<PathBuf>,
}

/// Work for the worker thread.
pub(super) enum Cmd {
    /// A dry run of one job.
    Preview {
        drive: String,
        job: Job,
        target: Target,
    },
    /// Run jobs in order. `approved` names the one job whose held plan the person saw and
    /// approved in its preview; every other plan that needs a review is held again.
    Sync {
        drive: String,
        jobs: Vec<(Job, Option<Plan>)>,
        target: Target,
        approved: Option<String>,
        low_priority: bool,
    },
    /// List connected volumes that could become drives.
    Volumes { taken: Vec<String> },
    /// Identify a volume and write its marker.
    Add {
        volume: VolumeChoice,
        key_only: bool,
    },
    /// Prune old archives of a drive.
    Clean {
        drive: String,
        target: Target,
        keep_days: u32,
    },
    /// Rewrite the vault files a drive already holds without their Hello slots: its Vault job
    /// copies, its archive and its sync folder. Once per arrival of a sure drive.
    Strip { drive: String, target: Target },
}

impl Cmd {
    /// The drive the command keeps busy. A strip keeps its drive busy and stoppable, but a run
    /// of the same drive may still queue behind it.
    fn drive(&self) -> &str {
        match self {
            Self::Preview { drive, .. }
            | Self::Sync { drive, .. }
            | Self::Clean { drive, .. }
            | Self::Strip { drive, .. } => drive,
            Self::Volumes { .. } | Self::Add { .. } => "",
        }
    }
}

/// What the worker reports back.
pub(super) enum Msg {
    /// A plan (or why there is none). Ends a `Preview`.
    Preview {
        drive: String,
        job: String,
        result: Result<Plan, String>,
    },
    /// Progress of the running job.
    Progress {
        drive: String,
        job: String,
        progress: Progress,
    },
    /// A plan that needs a person; nothing was written.
    Held { drive: String, job: Job, plan: Plan },
    /// A job ended.
    Done { drive: String, report: RunReport },
    /// A job could not run.
    Failed {
        drive: String,
        job: String,
        text: String,
        raw: String,
    },
    /// Older vault copies on the drive were rewritten without their Hello slots, or could not be.
    /// Ends `Strip`.
    Stripped {
        drive: String,
        result: Result<StripReport, String>,
    },
    /// A `Sync` ended.
    Idle { drive: String },
    /// Volumes for the Add menu. Ends `Volumes`.
    Volumes(Result<Vec<VolumeChoice>, String>),
    /// A drive was added. Ends `Add`.
    Added(Result<Added, String>),
    /// Archives were pruned. Ends `Clean`.
    Cleaned {
        drive: String,
        result: Result<usize, String>,
    },
}

impl Msg {
    fn ends_command(&self) -> bool {
        !matches!(
            self,
            Self::Progress { .. } | Self::Held { .. } | Self::Done { .. } | Self::Failed { .. }
        )
    }
}

/// Everything a worker thread needs.
pub(super) struct Io {
    pub(super) tx: Sender<Msg>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) ctx: egui::Context,
    pub(super) check: VaultHook,
}

impl Io {
    pub(super) fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        self.ctx.request_repaint();
    }
}

/// The queue, the one running command and its progress.
pub(super) struct Worker {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    busy: Option<String>,
    /// The running command is a strip.
    stripping: bool,
    queue: VecDeque<Cmd>,
    check: VaultHook,
    /// Progress of the running job.
    pub running: Option<Running>,
    /// Rate of the running job.
    pub rate: Rate,
}

impl Worker {
    /// An idle worker. `check` verifies the vault file for vault jobs.
    pub(super) fn new(check: VaultHook) -> Self {
        let (tx, rx) = unbounded();
        Self {
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            busy: None,
            stripping: false,
            queue: VecDeque::new(),
            check,
            running: None,
            rate: Rate::default(),
        }
    }

    /// The drive being synced, previewed, pruned or stripped.
    pub(super) fn busy_drive(&self) -> Option<&str> {
        self.busy.as_deref().filter(|id| !id.is_empty())
    }

    /// `drive` is busy with something a new sync must not queue behind: anything but a strip.
    pub(super) fn holds(&self, drive: &str) -> bool {
        !self.stripping && self.busy_drive() == Some(drive)
    }

    /// A command is running.
    pub(super) fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// A sync of `drive` waits in the queue.
    pub(super) fn queued(&self, drive: &str) -> bool {
        self.queue
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Sync { .. }) && cmd.drive() == drive)
    }

    /// Queue a command; `front` puts it before the others ("Sync now" on a queued drive).
    pub(super) fn submit(&mut self, cmd: Cmd, front: bool) {
        if front {
            self.queue.push_front(cmd);
        } else {
            self.queue.push_back(cmd);
        }
    }

    /// Ask the running sync of `drive` to stop and drop its queued ones.
    pub(super) fn stop(&mut self, drive: &str) {
        self.queue.retain(|cmd| cmd.drive() != drive);
        if self.busy.as_deref() == Some(drive) {
            self.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Start the next command when idle.
    pub(super) fn pump(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() {
            return;
        }
        let Some(cmd) = self.queue.pop_front() else {
            return;
        };
        self.cancel.store(false, Ordering::SeqCst);
        self.busy = Some(cmd.drive().to_owned());
        self.stripping = matches!(cmd, Cmd::Strip { .. });
        self.running = None;
        self.rate = Rate::default();
        let io = Io {
            tx: self.tx.clone(),
            cancel: self.cancel.clone(),
            ctx: ctx.clone(),
            check: self.check.clone(),
        };
        let spawned = std::thread::Builder::new()
            .name("sweeploom-drive-sync".to_owned())
            .spawn(move || run::execute(cmd, &io));
        if spawned.is_err() {
            (self.busy, self.stripping) = (None, false);
        }
    }

    /// Everything the thread said since the last call.
    pub(super) fn poll(&mut self) -> Vec<Msg> {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        for msg in &msgs {
            if let Msg::Progress {
                drive,
                job,
                progress,
            } = msg
            {
                self.rate.sample(progress.bytes_done, Instant::now());
                self.running = Some(Running {
                    drive: drive.clone(),
                    job: job.clone(),
                    progress: progress.clone(),
                });
            }
            if msg.ends_command() {
                self.busy = None;
                self.stripping = false;
                self.running = None;
            }
        }
        msgs
    }
}
