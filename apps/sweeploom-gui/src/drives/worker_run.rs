//! What the worker thread does with a command: plan, run, list, add and clean.

use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use sweeploom_drivesync::{
    Job, Plan, Progress, Roots, RunHooks, RunReport, Source, SyncError, TargetFs, TargetFsKind,
    VaultCheck,
};

use super::{Cmd, Io, Msg, Target, fs, volumes};

/// Progress goes to the UI at most this often (four a second).
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

pub(super) fn execute(cmd: Cmd, io: &Io) {
    match cmd {
        Cmd::Preview { drive, job, target } => {
            let result = plan_of(&job, &target, &io.cancel);
            io.send(Msg::Preview {
                drive,
                job: job.id,
                result,
            });
        }
        Cmd::Sync {
            drive,
            jobs,
            target,
            approved,
            low_priority,
        } => {
            let _background = low_priority.then(sweeploom_devices::background_io);
            sync(io, &drive, jobs, &target, approved.as_deref());
            io.send(Msg::Idle { drive });
        }
        Cmd::Volumes { taken } => io.send(Msg::Volumes(volumes::list(&taken))),
        Cmd::Add { volume, key_only } => io.send(Msg::Added(volumes::add(&volume, key_only))),
        Cmd::Clean {
            drive,
            target,
            keep_days,
        } => {
            let result = fs::clean(&target, keep_days);
            io.send(Msg::Cleaned { drive, result });
        }
    }
}

/// The paths of a job on a drive (B.2: every path goes through the GUID path).
pub(in crate::drives) fn roots(target: &Target, job: &Job) -> Result<Roots, String> {
    let guid = Path::new(&target.guid);
    let meta = guid.join(".sweeploom-sync");
    let (source, folder) = match &job.source {
        Source::Folder(path) => (path.clone(), guid.join(&target.root_dir).join(&job.target)),
        Source::Vault => (
            target.vault.clone().ok_or("No vault folder is set.")?,
            meta.join("vault"),
        ),
    };
    let kind = fs::kind_of(&target.fs);
    Ok(Roots {
        source,
        target: folder,
        meta,
        case_insensitive: cfg!(windows) || kind != TargetFsKind::Other,
        fs: kind,
    })
}

fn plan_of(job: &Job, target: &Target, cancel: &AtomicBool) -> Result<Plan, String> {
    let roots = roots(target, job)?;
    sweeploom_drivesync::plan(job, &roots, &*fs::target_fs(), cancel)
        .map_err(|error| message(&error))
}

fn sync(
    io: &Io,
    drive: &str,
    jobs: Vec<(Job, Option<Plan>)>,
    target: &Target,
    approved: Option<&str>,
) {
    let target_fs = fs::target_fs();
    strip_old_copies(io, drive, target);
    for (job, held) in jobs {
        if io.cancel.load(Ordering::SeqCst) {
            break;
        }
        let fail = |error: &SyncError| {
            let (job, text, raw) = (job.id.clone(), message(error), error.to_string());
            io.send(Msg::Failed {
                drive: drive.to_owned(),
                job,
                text,
                raw,
            });
        };
        let roots = match roots(target, &job) {
            Ok(roots) => roots,
            Err(text) => {
                fail(&SyncError::InvalidConfig(text));
                continue;
            }
        };
        // Only the plan the person saw, of the job they approved: never a fresh one.
        let seen = held.is_some() && approved == Some(job.id.as_str());
        let plan = match held.map_or_else(
            || sweeploom_drivesync::plan(&job, &roots, &*target_fs, &io.cancel),
            Ok,
        ) {
            Ok(plan) => plan,
            Err(error) => {
                fail(&error);
                continue;
            }
        };
        if plan.review.is_some() && !seen {
            io.send(Msg::Held {
                drive: drive.to_owned(),
                job,
                plan,
            });
            continue;
        }
        match run_job(io, drive, &job, &plan, &roots, &*target_fs) {
            Ok(report) => io.send(Msg::Done {
                drive: drive.to_owned(),
                report,
            }),
            Err(error) => fail(&error),
        }
    }
}

/// Before the jobs of an arrival: vault copies from before the strip lose their Hello slots.
/// Says nothing when there was nothing to do.
fn strip_old_copies(io: &Io, drive: &str, target: &Target) {
    let result = fs::strip_copies(target).map_err(|error| error.to_string());
    if matches!(&result, Ok(report) if report.rewritten == 0 && report.failed.is_empty()) {
        return;
    }
    io.send(Msg::Stripped {
        drive: drive.to_owned(),
        result,
    });
}

fn run_job(
    io: &Io,
    drive: &str,
    job: &Job,
    plan: &Plan,
    roots: &Roots,
    target_fs: &dyn TargetFs,
) -> Result<RunReport, SyncError> {
    let last = Cell::new(None::<Instant>);
    let progress = |progress: Progress| {
        let now = Instant::now();
        if due(last.get(), now) {
            last.set(Some(now));
            io.send(Msg::Progress {
                drive: drive.to_owned(),
                job: job.id.clone(),
                progress,
            });
        }
    };
    let now = SystemTime::now;
    let vault = job.source == Source::Vault;
    let hooks = RunHooks {
        progress: &progress,
        verify_vault: vault.then(|| &*io.check as &dyn Fn(&[u8]) -> Result<VaultCheck, String>),
        prepare_vault: Some(&fs::prepare_vault),
        now: &now,
    };
    sweeploom_drivesync::run(plan, job, roots, target_fs, &hooks, &io.cancel)
}

/// True when a progress message may go out (at most four a second).
pub(in crate::drives) fn due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.duration_since(at) >= PROGRESS_EVERY)
}

/// One sentence for a failed plan or run. Raw OS text goes to the log and the report only.
pub(in crate::drives) fn message(error: &SyncError) -> String {
    match error {
        SyncError::SourceMissing => {
            "The source folder is missing or cannot be read. Nothing was changed."
        }
        SyncError::TargetMismatch => {
            "This is not the drive the job was made for. Nothing was changed."
        }
        SyncError::NoSpace { .. } => "There is not enough free space on the drive.",
        SyncError::Io(_) => "The drive could not be read or written.",
        SyncError::Manifest(_) => "The sync record on the drive cannot be read.",
        SyncError::InvalidConfig(text) => return format!("A setting is not allowed: {text}"),
        SyncError::Cancelled => "Stopped.",
        SyncError::NotBuilt => "Drive Sync is not available in this build yet.",
    }
    .to_owned()
}

/// Bytes per second, smoothed, for "12 MB/s · 2 min".
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::drives) struct Rate {
    at: Option<(Instant, u64)>,
    per_s: f64,
}

impl Rate {
    /// A fixed rate for shots and tests.
    #[cfg(any(test, debug_assertions))]
    pub(in crate::drives) fn fake(per_s: f64) -> Self {
        Self { at: None, per_s }
    }

    /// Take a sample of the bytes done so far.
    pub(in crate::drives) fn sample(&mut self, bytes: u64, now: Instant) {
        if let Some((at, before)) = self.at {
            let secs = now.duration_since(at).as_secs_f64();
            if secs > 0.0 {
                let fresh = bytes.saturating_sub(before) as f64 / secs;
                self.per_s = if self.per_s == 0.0 {
                    fresh
                } else {
                    self.per_s * 0.7 + fresh * 0.3
                };
            }
        }
        self.at = Some((now, bytes));
    }

    /// "12 MB/s · 2 min left", or empty before the first rate.
    pub(in crate::drives) fn text(&self, remaining: u64) -> String {
        if self.per_s < 1.0 {
            return String::new();
        }
        let secs = (remaining as f64 / self.per_s).ceil() as u64;
        let left = if secs >= 90 {
            format!("{} min", secs.div_ceil(60))
        } else {
            format!("{secs} s")
        };
        format!(
            "{}/s \u{b7} {left}",
            crate::format::format_bytes(self.per_s as u64)
        )
    }
}

/// The latest progress and whose it is.
#[derive(Clone, Debug)]
pub(in crate::drives) struct Running {
    /// Drive id.
    pub drive: String,
    /// Job id.
    pub job: String,
    /// Counts.
    pub progress: Progress,
}

impl Running {
    /// Percent of the bytes (or the files when sizes are unknown).
    pub(in crate::drives) fn pct(&self) -> u8 {
        let p = &self.progress;
        let (done, all) = if p.bytes_total > 0 {
            (p.bytes_done, p.bytes_total)
        } else {
            (p.files_done as u64, p.files_total as u64)
        };
        (done.min(all) * 100)
            .checked_div(all)
            .map_or(0, |pct| pct as u8)
    }
}
