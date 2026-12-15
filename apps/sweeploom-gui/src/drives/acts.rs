//! Everything the page's actions change: settings, dialogs and queued work (B.7).

use std::path::PathBuf;

use eframe::egui;
use sweeploom_drivesync::{DriveConfig, Job, Plan};

use super::config_rules::JobExt;
use super::flow::{self, toast};
use super::ui_drive::open_in_manager;
use super::ui_editor::{AddDrive, Editor};
use super::ui_preview::Preview;
use super::ui_report::{Confirm, Report};
use super::ui_tab::{Act, Dialog, open_add};
use super::worker::{Added, Cmd};
use super::{DriveId, Drives};
use crate::app::SweepLoomApp;
use crate::nav::Dest;
use crate::theme::Tone;
use crate::top_tabs::{SettingsView, VaultView};

/// Change one drive's settings and save them.
fn edit<R>(drives: &mut Drives, id: &str, change: impl FnOnce(&mut DriveConfig) -> R) -> Option<R> {
    let drive = drives.cfg.drives.iter_mut().find(|drive| drive.id == id)?;
    let out = change(drive);
    flow::persist(drives);
    Some(out)
}

/// Arm or disarm a drive to lock this PC when it is removed.
pub(super) fn set_lock(drives: &mut Drives, id: &DriveId, on: bool) {
    edit(drives, &id.0, |drive| drive.lock_on_removal = on);
}

/// A drive the worker identified: save it, remember its GUID path, select it.
pub(super) fn add_drive(drives: &mut Drives, added: Added) {
    if drives.cfg.drives.len() >= sweeploom_drivesync::LIMITS.drives {
        toast(drives, "At most 16 drives can be set up.", Tone::Caution);
        return;
    }
    let marker = &added.config.key.marker;
    let twin = drives
        .cfg
        .drives
        .iter()
        .find(|drive| drive.key.marker == *marker && !marker.is_nil());
    if let Some(twin) = twin {
        // A copied or imaged stick carries the marker of the drive it was copied from; two
        // drives with one marker would bind as each other.
        let text = format!(
            "This drive is a copy of \u{201c}{}\u{201d}: it carries the same mark. Delete the .sweeploom-sync folder on it, then add it again.",
            twin.name
        );
        toast(drives, text, Tone::Warn);
        return;
    }
    let id = added.config.id.clone();
    let name = added.config.name.clone();
    drives.guids.insert(id.clone(), added.guid);
    drives.ui.free.insert(id.clone(), added.free);
    drives.ui.selected = Some(DriveId(id));
    drives.cfg.drives.push(added.config);
    flow::persist(drives);
    flow::persist_guids(drives);
    drives.log.line(&format!("drive added {name}"));
    toast(drives, format!("Added {name}."), Tone::Ok);
}

fn open_editor(drives: &mut Drives, id: &str, job: Option<&str>) {
    let Some(drive) = drives.drive(id).cloned() else {
        return;
    };
    let job = match job {
        Some("") => drive.jobs.first().cloned(),
        Some(job) => drive.jobs.iter().find(|j| j.id == job).cloned(),
        None => None,
    };
    let known_on = match (&drives.ui.volumes, drives.guids.get(id)) {
        (super::ui_tab::VolumeList::Ready(list), Some(guid)) => list
            .iter()
            .any(|v| &v.guid == guid && v.bitlocker == sweeploom_disks::BitLocker::On),
        _ => false,
    };
    let first = !drive.jobs.iter().any(|j| !j.is_vault());
    let warn = job.is_none() && first && !known_on;
    drives.ui.dialog = Some(Dialog::Editor(Box::new(Editor::new(&drive, job, warn))));
}

fn open_preview(drives: &mut Drives, id: &str, job: &str) {
    let (drive, target) = match flow::prepare(drives, id) {
        Ok(pair) => pair,
        Err(text) => return toast(drives, text, Tone::Caution),
    };
    let held = drives
        .held
        .get(id)
        .and_then(|all| all.first())
        .map(|(job, plan)| (job.clone(), plan.clone()));
    let pick = |wanted: &str| {
        drive
            .jobs
            .iter()
            .find(|j| j.id == wanted && j.enabled)
            .cloned()
    };
    let job = pick(job)
        .or_else(|| held.as_ref().map(|(job, _)| job.clone()))
        .or_else(|| drive.jobs.iter().find(|j| j.enabled).cloned());
    let Some(job) = job else {
        return toast(drives, "Add a folder to preview first.", Tone::Caution);
    };
    let mut preview = Preview::new(&drive.name, id, &job);
    match held.filter(|(held, _)| held.id == job.id) {
        Some((_, plan)) => preview.set(Ok(plan)),
        None => drives.worker.submit(
            Cmd::Preview {
                drive: id.to_owned(),
                job,
                target,
            },
            true,
        ),
    }
    drives.ui.dialog = Some(Dialog::Preview(Box::new(preview)));
}

fn run_plan(drives: &mut Drives, id: &str, job: Job, plan: Plan) {
    let held = drives.held.entry(id.to_owned()).or_default();
    held.retain(|(old, _)| old.id != job.id);
    let approved = job.id.clone();
    held.push((job, plan));
    flow::request_sync(drives, id, true, Some(&approved));
}

fn open_report(drives: &mut Drives, id: &str, job: Option<String>) {
    let name = drives
        .drive(id)
        .map_or_else(String::new, |d| d.name.clone());
    let runs = drives.ui.last.get(id).cloned().unwrap_or_default();
    let runs: Vec<_> = runs
        .into_iter()
        .filter(|run| job.as_ref().is_none_or(|j| &run.job == j))
        .collect();
    if runs.is_empty() {
        return toast(drives, "There is no report yet.", Tone::Muted);
    }
    drives.ui.dialog = Some(Dialog::Report(Box::new(Report::new(&name, runs))));
}

fn ask(
    drives: &mut Drives,
    id: &str,
    job: Option<String>,
    kind: fn(DriveId, String, String) -> Confirm,
) {
    let name = drives
        .drive(id)
        .map_or_else(String::new, |d| d.name.clone());
    let what = job
        .as_deref()
        .and_then(|j| drives.drive(id)?.jobs.iter().find(|x| x.id == j))
        .map(|j| j.name.clone());
    let confirm = kind(
        DriveId(id.to_owned()),
        what.unwrap_or(name),
        job.unwrap_or_default(),
    );
    drives.ui.dialog = Some(Dialog::Confirm(confirm));
}

fn forget(drives: &mut Drives, id: &str) {
    drives.cfg.drives.retain(|d| d.id != id);
    drives.guids.remove(id);
    drives.notes.remove(id);
    drives.held.remove(id);
    drives.ui.last.remove(id);
    drives.log.line(&format!("drive forgotten {id}"));
    flow::persist(drives);
    flow::persist_guids(drives);
}

fn open_on_drive(drives: &mut Drives, id: &str) {
    let letter = drives
        .rows()
        .into_iter()
        .find(|row| row.id.0 == id)
        .and_then(|row| row.letter);
    match letter {
        Some(c) => open_in_manager(&PathBuf::from(format!("{c}:\\"))),
        None => toast(drives, "The drive is not connected.", Tone::Muted),
    }
}

/// Apply what the user asked for in the frame that was just drawn.
pub(super) fn apply(app: &mut SweepLoomApp, ctx: &egui::Context, acts: Vec<Act>) {
    for act in acts {
        one(app, ctx, act);
    }
}

fn one(app: &mut SweepLoomApp, ctx: &egui::Context, act: Act) {
    match act {
        Act::Settings => app.go(Dest::SettingsView(SettingsView::DriveSync)),
        Act::UnlockVault => app.go(Dest::VaultView(VaultView::Items)),
        Act::TurnOnAutostart => {
            if let Err(text) = crate::autostart::set_enabled(true) {
                toast(&mut app.drives, text, Tone::Warn);
            }
            app.drives.autostart = None;
        }
        act => drive_act(&mut app.drives, act),
    }
    ctx.request_repaint();
}

fn drive_act(d: &mut Drives, act: Act) {
    match act {
        Act::Select(id) => {
            d.ui.selected = Some(id);
            d.ui.rename = None;
        }
        Act::OpenAdd => open_add(d),
        Act::PickVolume(volume) => d.ui.dialog = Some(Dialog::Add(Box::new(AddDrive::new(volume)))),
        Act::AddDrive(volume, key_only) => d.worker.submit(Cmd::Add { volume, key_only }, true),
        Act::SyncAll => d.sync_now(None),
        Act::Sync(id) => d.sync_now(Some(&id)),
        Act::Stop(id) => d.stop(&id),
        Act::Confirm(id) => d.link.confirm(id),
        Act::Decline(id) => d.link.decline(id),
        Act::AddFolder(id) => open_editor(d, &id.0, None),
        Act::EditJob(id, job) => open_editor(d, &id.0, Some(&job)),
        Act::PreviewJob(id, job) => open_preview(d, &id.0, &job),
        Act::RunPlan(id, job, plan) => run_plan(d, &id.0, job, *plan),
        Act::JobOn(id, job, on) => {
            edit(d, &id.0, |drive| {
                drive
                    .jobs
                    .iter_mut()
                    .filter(|j| j.id == job)
                    .for_each(|j| j.enabled = on);
            });
        }
        Act::AskRemoveJob(id, job) => ask(d, &id.0, Some(job), Confirm::remove_job),
        Act::RemoveJob(id, job) => {
            edit(d, &id.0, |drive| drive.jobs.retain(|j| j.id != job));
        }
        Act::SaveJob(id, job) => {
            edit(d, &id.0, |drive| {
                match drive.jobs.iter_mut().find(|j| j.id == job.id) {
                    Some(old) => *old = *job,
                    None => drive.jobs.push(*job),
                }
            });
        }
        Act::Report(id, job) => open_report(d, &id.0, job),
        act => drive_flags(d, act),
    }
}

fn drive_flags(d: &mut Drives, act: Act) {
    match act {
        Act::SetAuto(id, on) => {
            edit(d, &id.0, |drive| drive.auto_start = on);
        }
        Act::SetLock(id, on) => {
            edit(d, &id.0, |drive| drive.lock_on_removal = on);
        }
        Act::SetLockVault(id, on) => {
            edit(d, &id.0, |drive| drive.lock_vault_on_removal = on);
        }
        Act::Rename(id, name) => {
            edit(d, &id.0, |drive| drive.name = name);
        }
        Act::OpenOnDrive(id) => open_on_drive(d, &id.0),
        Act::AskClean(id) => ask(d, &id.0, None, Confirm::clean),
        Act::Clean(id) => match flow::prepare(d, &id.0) {
            Ok((_, target)) => {
                let keep_days = d.opts.keep_days;
                d.worker.submit(
                    Cmd::Clean {
                        drive: id.0,
                        target,
                        keep_days,
                    },
                    false,
                );
            }
            Err(text) => toast(d, text, Tone::Caution),
        },
        Act::AskForget(id) => ask(d, &id.0, None, Confirm::forget),
        Act::Forget(id) => forget(d, &id.0),
        Act::ShowFile => {
            if let Some(dir) = d.paths.as_ref().and_then(|p| p.config.parent()) {
                open_in_manager(dir);
            }
        }
        _ => {}
    }
}
