//! What happens to a drive over time: sync requests and the worker's answers. No egui drawing.

use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use sweeploom_drivesync::{DriveConfig, Outcome};

use super::Drives;
use super::config_io::{self, LastRun, Status};
use super::config_rules::{self, JobExt};
use super::state::RunStatus;
use super::ui_tab::Dialog;
use super::worker::{Cmd, Msg, Target};
use crate::theme::Tone;

pub(super) use super::rows::{Toast, persist, persist_guids, row_of, toast, tooltip, vault_hook};

/// The settings and the address of a drive that can be written to now, or the sentence that says
/// why not.
pub(super) fn prepare(drives: &Drives, id: &str) -> Result<(DriveConfig, Target), String> {
    let drive = drives
        .drive(id)
        .cloned()
        .ok_or("This drive is not set up.")?;
    let rows = drives.rows();
    let Some(row) = rows.iter().find(|row| row.id.0 == id && row.present) else {
        return Err(format!("Connect {} first.", drive.name));
    };
    if !row.sure {
        return Err(format!(
            "SweepLoom is not sure this is {}. Answer the question on its row first.",
            drive.name
        ));
    }
    if config_rules::problem(&drive).is_some() {
        return Err("Fix the settings of this drive first.".to_owned());
    }
    let guid = drives
        .guids
        .get(id)
        .cloned()
        .ok_or("SweepLoom has not recognized this drive yet.")?;
    let target = Target {
        guid,
        root_dir: drive.root_dir.clone(),
        fs: drive.key.fs.clone(),
        vault: Drives::has_vault_job(&drive)
            .then(|| (drives.vault_file)())
            .flatten(),
    };
    Ok((drive, target))
}

/// The sentence that says why a sync of this drive cannot start now, if it cannot.
pub(super) fn refusal(drives: &Drives, id: &str) -> Option<String> {
    match prepare(drives, id) {
        Ok((drive, _)) if drive.jobs.iter().any(|job| job.enabled) => None,
        Ok(_) => Some("Add a folder to sync first.".to_owned()),
        Err(text) => Some(text),
    }
}

/// Queue a sync of one drive. `front` puts it first; `approved` names the one job whose held
/// plan was reviewed and may run. False when nothing was queued.
pub(super) fn request_sync(
    drives: &mut Drives,
    id: &str,
    front: bool,
    approved: Option<&str>,
) -> bool {
    if drives.worker.busy_drive() == Some(id) || (drives.worker.queued(id) && !front) {
        return false;
    }
    let (drive, target) = match prepare(drives, id) {
        Ok(pair) if pair.0.jobs.iter().any(|job| job.enabled) => pair,
        Ok(_) => {
            toast(drives, "Add a folder to sync first.", Tone::Caution);
            return false;
        }
        Err(text) => {
            toast(drives, text, Tone::Caution);
            return false;
        }
    };
    let mut held = drives.held.remove(id).unwrap_or_default();
    let jobs = drive
        .jobs
        .iter()
        .filter(|job| job.enabled)
        .map(|job| {
            let plan = held
                .iter()
                .position(|(held, _)| held.id == job.id)
                .filter(|_| approved == Some(job.id.as_str()));
            (job.clone(), plan.map(|at| held.swap_remove(at).1))
        })
        .collect::<Vec<_>>();
    drives.notes.entry(id.to_owned()).or_default().review = None;
    drives.notes.entry(id.to_owned()).or_default().failed = None;
    drives.log.line(&format!(
        "run start drive={} jobs={}",
        drive.name,
        jobs.len()
    ));
    let low_priority = drives.opts.low_priority;
    drives.worker.submit(
        Cmd::Sync {
            drive: id.to_owned(),
            jobs,
            target,
            approved: approved.map(str::to_owned),
            low_priority,
        },
        front,
    );
    true
}

/// Take one answer of the worker.
pub(super) fn on_msg(drives: &mut Drives, ctx: &egui::Context, msg: Msg) {
    match msg {
        Msg::Progress { .. } => {}
        Msg::Preview { drive, job, result } => {
            if let Some(Dialog::Preview(preview)) = &mut drives.ui.dialog
                && preview.is(&drive, &job)
            {
                preview.set(result);
            }
        }
        Msg::Held { drive, job, plan } => {
            let reason = plan.review.clone();
            let name = job.name.clone();
            drives
                .log
                .line(&format!("needs-review drive={drive} job={name}"));
            drives
                .held
                .entry(drive.clone())
                .or_default()
                .retain(|(old, _)| old.id != job.id);
            drives
                .held
                .entry(drive.clone())
                .or_default()
                .push((job, plan));
            drives.notes.entry(drive).or_default().review = reason;
        }
        Msg::Done { drive, report } => done(drives, &drive, &report),
        Msg::Failed {
            drive,
            job,
            text,
            raw,
        } => failed(drives, &drive, &job, text, &raw),
        Msg::Stripped { drive, result } => super::strip_note::on_stripped(drives, &drive, result),
        Msg::Idle { drive } => idle(drives, &drive),
        Msg::Volumes(result) => drives.ui.set_volumes(result),
        Msg::Added(result) => match result {
            Ok(added) => super::ui_jobs::add_drive(drives, added),
            Err(text) => toast(drives, text, Tone::Warn),
        },
        Msg::Cleaned { drive, result } => {
            drives.log.line(&format!("clean-archive drive={drive}"));
            match result {
                Ok(0) => toast(
                    drives,
                    "The archive has nothing old to remove.",
                    Tone::Muted,
                ),
                Ok(n) => toast(
                    drives,
                    format!("Removed {n} old archive folders."),
                    Tone::Ok,
                ),
                Err(text) => toast(
                    drives,
                    format!("Could not clean the archive: {text}"),
                    Tone::Warn,
                ),
            }
        }
    }
    ctx.request_repaint();
}

fn job_name(drives: &Drives, drive: &str, job: &str) -> String {
    let found = drives
        .drive(drive)
        .and_then(|d| d.jobs.iter().find(|j| j.id == job));
    found.map_or_else(|| job.to_owned(), |job| job.name.clone())
}

fn remember(drives: &mut Drives, drive: &str, run: LastRun) {
    let all = drives.ui.last.entry(drive.to_owned()).or_default();
    config_io::merge_last(all, run);
    let all = all.clone();
    if let (Some(paths), false) = (&drives.paths, drives.fake.is_some()) {
        let _ = config_io::save_last(&paths.last, drive, &all);
    }
}

fn done(drives: &mut Drives, drive: &str, report: &sweeploom_drivesync::RunReport) {
    let name = job_name(drives, drive, &report.job);
    let run = config_io::summarize(&name, report);
    let line = format!(
        "run end drive={drive} job={name} outcome={:?} files={} errors={}",
        run.status,
        run.files,
        run.errors.len()
    );
    drives.log.line(&line);
    for (rel, text) in &run.errors {
        drives
            .log
            .line(&format!("error job={name} path={rel}: {text}"));
    }
    let vault_job = drives
        .drive(drive)
        .and_then(|d| d.jobs.iter().find(|j| j.id == report.job))
        .is_some_and(JobExt::is_vault);
    let note = drives.notes.entry(drive.to_owned()).or_default();
    match &report.outcome {
        Outcome::Done | Outcome::DoneWithErrors => {
            if vault_job {
                note.unverified = drives.unverified.swap(false, Ordering::SeqCst);
            }
        }
        Outcome::NeedsReview(reason) => note.review = Some(reason.clone()),
        Outcome::Failed(text) => note.failed = Some(text.clone()),
        Outcome::Cancelled | Outcome::DriveRemoved | Outcome::NoSpace { .. } => {
            if run.status != Status::Cancelled {
                note.failed = Some(super::ui_report::status_sentence(&run));
            }
        }
    }
    remember(drives, drive, run);
}

fn failed(drives: &mut Drives, drive: &str, job: &str, text: String, raw: &str) {
    let name = job_name(drives, drive, job);
    drives
        .log
        .line(&format!("run failed drive={drive} job={name}: {raw}"));
    drives.notes.entry(drive.to_owned()).or_default().failed = Some(text.clone());
    let run = LastRun {
        job: job.to_owned(),
        name,
        finished_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        status: Status::Failed,
        detail: text,
        files: 0,
        bytes: 0,
        archived: 0,
        conflicts: 0,
        skipped: 0,
        errors: vec![(String::new(), raw.to_owned())],
        archive_dir: None,
    };
    remember(drives, drive, run);
}

fn idle(drives: &mut Drives, drive: &str) {
    let name = drives
        .drive(drive)
        .map_or_else(|| drive.to_owned(), |d| d.name.clone());
    let note = drives.notes.get(drive);
    let (ended, status) = if note.is_some_and(|n| n.failed.is_some()) {
        (("Sync failed", Tone::Warn), RunStatus::Failed)
    } else if note.is_some_and(|n| n.review.is_some()) {
        (("Needs review", Tone::Caution), RunStatus::NeedsReview)
    } else {
        (("Synced", Tone::Ok), RunStatus::Finished { done: true })
    };
    toast(drives, format!("{} \u{b7} {name}", ended.0), ended.1);
    super::link::finished(drives, drive, status);
}
