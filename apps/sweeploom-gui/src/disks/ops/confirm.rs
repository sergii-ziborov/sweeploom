//! The confirm flow: the plan rebuilt from the form every frame, the GUI-side re-check
//! against a fresh read, the `requested` log entry, starting the runner, and every event
//! the runner sends back.

use std::time::Instant;

use sweeploom_disks::{
    Analysis, Block, DiskSnapshot, Extent, OpEvent, OpKind, OpRequest, Plan, Rule, fingerprint,
    plan, protocol,
};

use super::forms;
use super::log;
use super::state::{Run, Stage};
use crate::app::SweepLoomApp;

fn changed(text: &str) -> Block {
    Block {
        rule: Rule::LayoutChanged,
        text: text.to_owned(),
    }
}

/// Rebuild the plan from the form's values. Pure and cheap: runs every frame.
pub(crate) fn replan(app: &mut SweepLoomApp) {
    let Some(dialog) = app.disks.ops.dialog.as_mut() else {
        return;
    };
    if dialog.stage != Stage::Form {
        return;
    }
    let Some(snap) = app.disks.data.snapshot() else {
        dialog.plan = Err(Block {
            rule: Rule::Unsupported,
            text: "The disks have not been read yet.".to_owned(),
        });
        return;
    };
    let analysis = app.disks.data.analysis(&dialog.disk);
    let target = forms::target(snap, &dialog.selection);
    dialog.plan = plan::plan(snap, &dialog.form.op(), &target, analysis);
}

/// The GUI's own re-check right before the runner starts: the disk is still there with
/// the same fingerprint, the target with the same kind and volume, and a plan made on the
/// fresh read still passes every check.
pub(crate) fn revalidate(
    plan: &Plan,
    fresh: &DiskSnapshot,
    analysis: Option<&Analysis>,
) -> Result<(), Block> {
    let disk = fresh
        .disks
        .iter()
        .find(|d| d.id.unique == plan.target.disk.unique)
        .ok_or_else(|| changed("The disk is gone. The layout was read again."))?;
    if fingerprint::of_disk(disk) != plan.fingerprint {
        return Err(changed(
            "The disk layout changed since this was planned. It was read again; nothing was done.",
        ));
    }
    let again =
        plan::plan(fresh, &plan.op, &plan.target, analysis).map_err(|refusal| {
            match refusal.rule {
                Rule::LayoutChanged => refusal,
                _ => changed(&refusal.text),
            }
        })?;
    match plan::first_failure(&again) {
        Some(failure) => Err(failure),
        None => Ok(()),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The confirm button was pressed (or Enter, when it is enabled).
pub(crate) fn confirm(app: &mut SweepLoomApp) {
    let Some(dialog) = app.disks.ops.dialog.as_ref() else {
        return;
    };
    if !dialog.confirmable() || super::busy(app) {
        return;
    }
    let Ok(plan) = dialog.plan.clone() else {
        return;
    };
    let token = dialog.token.trim().to_owned();
    let app_data = app.locations.app_data.clone();
    let fresh = app.disks.data.backend().snapshot();
    let id = protocol::new_id();
    let analysis = app.disks.data.analysis(&plan.target.disk).cloned();
    let checked = match &fresh {
        Ok(fresh) => revalidate(&plan, fresh, analysis.as_ref()),
        Err(error) => Err(changed(&format!("Could not read the disks again: {error}"))),
    };
    if let Err(block) = checked {
        log::event(&app_data, &id, &OpEvent::Blocked(block.clone()));
        if let Some(dialog) = app.disks.ops.dialog.as_mut() {
            dialog.stage = Stage::Blocked(block);
        }
        app.disks.data.want_snapshot();
        return;
    }
    let request = OpRequest {
        v: protocol::VERSION,
        pipe: protocol::pipe_name(&id),
        id: id.clone(),
        op: plan.op.clone(),
        target: plan.target.clone(),
        fingerprint: plan.fingerprint.clone(),
        token,
        issued_ms: now_ms(),
        client_sid: String::new(),
        client_pid: std::process::id(),
    };
    let disk = fresh.ok().and_then(|s| {
        s.disks
            .into_iter()
            .find(|d| d.id.unique == plan.target.disk.unique)
    });
    log::requested(&app_data, &request, disk.as_ref());
    let started = app.disks.ops.runner.start(request);
    let Some(dialog) = app.disks.ops.dialog.as_mut() else {
        return;
    };
    match started {
        Ok(handle) => {
            let mut run = Run::new(id, Some(handle), plan.cancellable);
            run.note(format!("Started {}", protocol::op_name(&plan.op)));
            dialog.run = Some(run);
            dialog.stage = Stage::Waiting;
        }
        Err(error) => {
            log::event(&app_data, &id, &OpEvent::Lost(error.to_string()));
            dialog.stage = Stage::Failed {
                text: error.to_string(),
                after_run: false,
            };
        }
    }
}

/// The log notes of every phase up to and including `phase`, for injected shots.
#[cfg(debug_assertions)]
pub(crate) fn steps_before(phase: sweeploom_disks::Phase) -> Vec<&'static str> {
    use sweeploom_disks::Phase;
    let order = [
        Phase::Permission,
        Phase::Recheck,
        Phase::Lock,
        Phase::Run,
        Phase::Verify,
    ];
    let last = order.iter().position(|p| *p == phase).unwrap_or(0);
    order[..=last].iter().map(|p| phase_note(*p)).collect()
}

/// Confirm the open dialog and wait (at most 10 s) for the runner to finish, applying
/// every event. For shots on the fake runner only.
#[cfg(debug_assertions)]
pub(crate) fn run_to_end(app: &mut SweepLoomApp) {
    if let Some(dialog) = app.disks.ops.dialog.as_mut()
        && dialog.stage.running()
        && dialog.run.as_ref().is_some_and(|r| r.handle.is_none())
    {
        // An injected Running state has no runner behind it: start for real.
        dialog.stage = Stage::Form;
        dialog.run = None;
    }
    confirm(app);
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while super::busy(app) && Instant::now() < deadline {
        let next = app
            .disks
            .ops
            .dialog
            .as_ref()
            .and_then(|d| d.run.as_ref())
            .and_then(|r| r.handle.as_ref())
            .map(|h| h.events.recv_timeout(std::time::Duration::from_millis(100)));
        match next {
            Some(Ok(event)) => apply(app, event),
            Some(Err(crossbeam_channel::RecvTimeoutError::Timeout)) => {}
            _ => apply(app, OpEvent::Lost("The fake runner stopped.".to_owned())),
        }
    }
}

fn phase_note(phase: sweeploom_disks::Phase) -> &'static str {
    match phase {
        sweeploom_disks::Phase::Permission => "Asking Windows for permission",
        sweeploom_disks::Phase::Recheck => "Re-checking the layout",
        sweeploom_disks::Phase::Lock => "Checking that nothing is using the volume",
        sweeploom_disks::Phase::Run => "Running",
        sweeploom_disks::Phase::Verify => "Reading the new layout",
    }
}

/// Apply one runner event to the dialog, the log and the data.
pub(crate) fn apply(app: &mut SweepLoomApp, event: OpEvent) {
    let app_data = app.locations.app_data.clone();
    let Some(dialog) = app.disks.ops.dialog.as_mut() else {
        return;
    };
    let Some(run) = dialog.run.as_mut() else {
        return;
    };
    log::event(&app_data, &run.id, &event);

    let mut reread = false;
    match event {
        OpEvent::Hello { .. } => {
            run.note("Permission granted");
            dialog.stage = Stage::Running;
        }
        OpEvent::Phase(phase) => {
            run.phase = Some(phase);
            run.note(phase_note(phase));
            if phase != sweeploom_disks::Phase::Permission {
                dialog.stage = Stage::Running;
            }
        }
        OpEvent::Progress { pct, text } => run.progress = Some((pct, text)),
        OpEvent::Log(text) => run.note(text),
        OpEvent::Blocked(block) => {
            run.end();
            dialog.stage = Stage::Blocked(block);
            reread = true;
        }
        OpEvent::Done {
            ok, text, analysis, ..
        } => {
            run.end();
            let after_run = run.past_run();
            dialog.stage = if ok {
                Stage::Done(text)
            } else {
                Stage::Failed {
                    text: text.chars().take(400).collect(),
                    after_run,
                }
            };
            if ok {
                let extent = match dialog.plan.as_ref().map(|p| &p.op) {
                    Ok(OpKind::NewVolume { extent, .. }) => *extent,
                    _ => dialog
                        .plan
                        .as_ref()
                        .map_or(Extent::new(0, 0), |p| p.target.extent),
                };
                app.disks.ops.flash = Some((extent, Instant::now()));
            }
            if let Some(analysis) = analysis {
                app.disks.data.store_analysis(analysis);
            }
            reread = true;
        }
        OpEvent::Lost(text) => {
            run.end();
            dialog.stage = Stage::Failed {
                text,
                after_run: run.past_run(),
            };
            reread = true;
        }
        OpEvent::Declined => {
            run.end();
            dialog.stage = Stage::Declined;
        }
    }
    if reread {
        app.disks.data.want_snapshot();
    }
}
