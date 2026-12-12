//! Executing a plan (B.4.2-B.4.5, B.4.8).
//!
//! Order: folders and case renames, then copies, updates and conflicts in plan order, then (Mirror
//! only, when every copy succeeded and the manifest was complete at the start, after a fresh
//! identity check) the deletes, each a move into the archive.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::SyncError;
use crate::archive::{self, prune_archive};
use crate::clock::Stamp;
use crate::copy::{self, Copied, Place};
use crate::fold::Keyer;
use crate::fs::TargetFs;
use crate::manifest;
use crate::report::{Outcome, RunHooks, RunReport};
use crate::roots::{check_job, source_root};
use crate::run_state::{Cx, Fail, St, identity};
use crate::source::{RealSource, SourceFs};
use crate::types::{Action, ConflictRule, Job, Mode, Plan, Roots, Source};
use crate::vault_job;
use crate::walk::RelPath;

/// Archive retention applied after a `Done` run (B.4.8 #11 defaults).
const KEEP_DAYS: u32 = 30;
const KEEP_RUNS: usize = 5;

/// Run `plan`. Checks `cancel` between files and every 1 MiB.
///
/// The caller decides whether a plan with a `review` may run (a person said "Run anyway");
/// auto-start never passes one here.
pub fn run(
    plan: &Plan,
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    hooks: &RunHooks<'_>,
    cancel: &AtomicBool,
) -> Result<RunReport, SyncError> {
    run_with(plan, job, roots, fs, &RealSource, hooks, cancel)
}

/// [`run`] with the source side given.
pub(crate) fn run_with(
    plan: &Plan,
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    src: &dyn SourceFs,
    hooks: &RunHooks<'_>,
    cancel: &AtomicBool,
) -> Result<RunReport, SyncError> {
    check_job(job, roots)?;
    if job.source == Source::Vault {
        return vault_job::run(job, roots, fs, src, hooks);
    }
    if plan.job != job.id {
        return Err(SyncError::InvalidConfig(
            "this plan belongs to another job".into(),
        ));
    }
    let source = source_root(job, roots, src)?;
    let started = (hooks.now)();
    let loaded = manifest::load(fs, &roots.meta, &job.id)?;
    let fresh = loaded.man.is_fresh();
    let complete = loaded.man.complete && !fresh;
    let cx = Cx {
        job,
        roots,
        fs,
        src,
        source,
        hooks,
        cancel,
        keyer: Keyer {
            ci: roots.case_insensitive,
        },
        stamp: Stamp::of(started),
        keep: job.keep_versions || job.mode == Mode::Mirror || fresh,
        ident: identity(fs, roots),
    };
    let (files_total, bytes_total) = work(plan);
    let mut st = St::new(loaded.man, files_total, bytes_total, started);
    let mut stop = start(&cx, &mut st).err();
    if stop.is_none() {
        stop = copy_phase(&cx, &mut st, plan);
    }
    let mut mirror_ok = false;
    if stop.is_none() && job.mode == Mode::Mirror && complete && st.failed == 0 {
        stop = delete_phase(&cx, &mut st, plan);
        mirror_ok = stop.is_none();
    }
    let mut outcome = stop.unwrap_or(if st.failed == 0 {
        Outcome::Done
    } else {
        Outcome::DoneWithErrors
    });
    if let Some(o) = end(&cx, &mut st, &outcome, mirror_ok) {
        outcome = o;
    }
    if outcome == Outcome::Done {
        let _ = prune_archive(&roots.meta, fs, KEEP_DAYS, KEEP_RUNS, (hooks.now)());
    }
    st.progress(&cx, None);
    Ok(RunReport {
        job: job.id.clone(),
        started,
        finished: (hooks.now)(),
        outcome,
        totals: st.totals,
        archived: st.archived,
        errors: st.errors,
        archive_dir: (st.archived > 0).then(|| archive::root(&roots.meta).join(cx.stamp.archive())),
    })
}

/// Files and bytes the run will copy.
fn work(plan: &Plan) -> (usize, u64) {
    plan.actions.iter().fold((0, 0), |(n, b), a| match a {
        Action::Copy { size, .. } | Action::Update { size, .. } => (n + 1, b + size),
        Action::Conflict { resolution, .. } if *resolution != ConflictRule::Skip => (n + 1, b),
        _ => (n, b),
    })
}

/// Mark the manifest incomplete with this run's stamp, and open the journal.
fn start(cx: &Cx<'_>, st: &mut St) -> Result<(), Outcome> {
    st.man.complete = false;
    st.man.run = cx.stamp.archive();
    let stop = |f: Fail| match f {
        Fail::Stop(o) => o,
        Fail::File(t) => Outcome::Failed(t),
    };
    st.flush(cx).map_err(stop)?;
    if let Err(e) = cx.fs.create_dir_all(&cx.roots.target) {
        return Err(stop(cx.fail(st, &e)));
    }
    match manifest::open_journal(cx.fs, &cx.roots.meta, &cx.job.id) {
        Ok(j) => st.journal = Some(j),
        Err(e) => return Err(stop(cx.fail(st, &e))),
    }
    st.progress(cx, None);
    Ok(())
}

fn copy_phase(cx: &Cx<'_>, st: &mut St, plan: &Plan) -> Option<Outcome> {
    for a in &plan.actions {
        if cx.cancel.load(Ordering::Relaxed) {
            return Some(Outcome::Cancelled);
        }
        match step(cx, st, a) {
            Ok(()) => {}
            Err(Fail::Stop(o)) => return Some(o),
            Err(Fail::File(text)) => st.error(action_rel(a).clone(), text),
        }
    }
    None
}

fn step(cx: &Cx<'_>, st: &mut St, a: &Action) -> Result<(), Fail> {
    let io = |st: &St, e: std::io::Error| cx.fail(st, &e);
    match a {
        Action::MkDir { rel } => rel
            .under(&cx.roots.target)
            .and_then(|p| cx.fs.create_dir_all(&p))
            .map_err(|e| io(st, e)),
        Action::CaseRename { from, to } => copy::case_rename(cx, from, to).map_err(|e| io(st, e)),
        Action::Copy { rel, .. } => copied(cx, st, rel, Place::New, false),
        Action::Update { rel, archive, .. } => copied(
            cx,
            st,
            rel,
            Place::Replace {
                archive: *archive || cx.keep,
            },
            true,
        ),
        Action::Conflict { rel, resolution } => {
            st.totals.conflicts += 1;
            match resolution {
                ConflictRule::Skip => Ok(()),
                ConflictRule::SourceWins => counted(
                    copy::file(cx, st, rel, Place::Replace { archive: true }),
                    st,
                ),
                ConflictRule::KeepBoth => {
                    copy::keep_aside(cx, rel).map_err(|e| io(st, e))?;
                    counted(copy::file(cx, st, rel, Place::New), st)
                }
            }
        }
        Action::Skip { .. } => {
            st.totals.skipped += 1;
            Ok(())
        }
        Action::Delete { .. } => Ok(()),
    }
}

/// A copy or update, counted in the totals.
fn copied(cx: &Cx<'_>, st: &mut St, rel: &RelPath, place: Place, update: bool) -> Result<(), Fail> {
    match copy::file(cx, st, rel, place)? {
        Copied::Done(bytes) if update => {
            st.totals.update_files += 1;
            st.totals.update_bytes += bytes;
        }
        Copied::Done(bytes) => {
            st.totals.copy_files += 1;
            st.totals.copy_bytes += bytes;
        }
        Copied::Changing => st.totals.skipped += 1,
    }
    Ok(())
}

/// A conflict copy: only a source that kept changing is counted (as skipped).
fn counted(r: Result<Copied, Fail>, st: &mut St) -> Result<(), Fail> {
    if let Copied::Changing = r? {
        st.totals.skipped += 1;
    }
    Ok(())
}

fn delete_phase(cx: &Cx<'_>, st: &mut St, plan: &Plan) -> Option<Outcome> {
    let deletes: Vec<&RelPath> = plan
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::Delete { rel } => Some(rel),
            _ => None,
        })
        .collect();
    if deletes.is_empty() {
        return None;
    }
    if identity(cx.fs, cx.roots) != cx.ident {
        return Some(Outcome::Failed(
            "The drive changed before the delete step; nothing was deleted".into(),
        ));
    }
    for rel in deletes {
        if cx.cancel.load(Ordering::Relaxed) {
            return Some(Outcome::Cancelled);
        }
        match copy::delete(cx, st, rel) {
            Ok(true) => st.totals.delete_files += 1,
            Ok(false) => {}
            Err(e) => match cx.fail(st, &e) {
                Fail::Stop(o) => return Some(o),
                Fail::File(text) => st.error(rel.clone(), text),
            },
        }
    }
    None
}

/// Save the manifest (complete after `Done`/`DoneWithErrors`) and drop the journal. Returns a
/// replacement outcome when a finished run could not save it.
fn end(cx: &Cx<'_>, st: &mut St, outcome: &Outcome, mirror_ok: bool) -> Option<Outcome> {
    st.journal = None;
    let finished = matches!(outcome, Outcome::Done | Outcome::DoneWithErrors);
    if finished {
        st.man.complete = true;
        st.man.rebuilt = false;
        st.man.mirrored |= mirror_ok;
    }
    match manifest::save(cx.fs, &cx.roots.meta, &st.man) {
        Ok(()) => {
            let _ = manifest::drop_journal(cx.fs, &cx.roots.meta, &cx.job.id);
            None
        }
        Err(e) if finished => match cx.fail(st, &e) {
            Fail::Stop(o) => Some(o),
            Fail::File(t) => Some(Outcome::Failed(format!(
                "Could not save the sync manifest: {t}"
            ))),
        },
        Err(_) => None,
    }
}

fn action_rel(a: &Action) -> &RelPath {
    match a {
        Action::MkDir { rel }
        | Action::Copy { rel, .. }
        | Action::Update { rel, .. }
        | Action::Conflict { rel, .. }
        | Action::Delete { rel }
        | Action::Skip { rel, .. } => rel,
        Action::CaseRename { to, .. } => to,
    }
}
