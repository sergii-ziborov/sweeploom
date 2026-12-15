//! Diff of source, target and manifest (B.4.1-B.4.6, B.4.8).
//!
//! Planning writes nothing of the user's, but it does the housekeeping the spec puts at plan
//! time: it merges a run journal into the manifest, finishes or removes leftover part files,
//! and records target files found equal to the source (`origin = sync`).

use std::sync::atomic::AtomicBool;

use crate::SyncError;
use crate::diff::{self, DiffCtx};
use crate::fold::Keyer;
use crate::fs::TargetFs;
use crate::manifest;
use crate::review::{self, Counts};
use crate::roots::{check_job, source_root};
use crate::source::{RealSource, SourceFs};
use crate::target::{self, Recover};
use crate::types::{Job, Mode, Plan, Roots, Source, Warning};
use crate::vault_job;
use crate::walk::{self, WalkRules};

/// The preview line for a vault file a folder job leaves out.
pub(crate) const VAULT_LEFT_OUT: &str = "A vault file is never copied by a folder job: it can hold Windows Hello data. Add a Vault job to back up the vault";

/// What a run of `job` would do. Fails with `SourceMissing` when the source folder is gone,
/// `InvalidConfig` for a job or roots that break B.3 or B.4.8 #10, and `NoSpace` when the copies
/// do not fit. `Plan::review` says when a person must look first; auto-start never runs such a
/// plan.
pub fn plan(
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    cancel: &AtomicBool,
) -> Result<Plan, SyncError> {
    plan_with(job, roots, fs, &RealSource, cancel)
}

/// [`plan`] with the source side given.
pub(crate) fn plan_with(
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    src: &dyn SourceFs,
    cancel: &AtomicBool,
) -> Result<Plan, SyncError> {
    check_job(job, roots)?;
    if job.source == Source::Vault {
        return vault_job::plan(job, roots, fs, src);
    }
    let source = source_root(job, roots, src)?;
    let keyer = Keyer {
        ci: roots.case_insensitive,
    };
    let ci_match = cfg!(windows) || roots.case_insensitive;
    let loaded = manifest::load(fs, &roots.meta, &job.id)?;
    let mut man = loaded.man;
    let mut warnings: Vec<Warning> = loaded
        .warn
        .map(|text| Warning { text, rel: None })
        .into_iter()
        .collect();
    let mut tgt = target::list(fs, &roots.target, job, ci_match, cancel)?;
    let rec = Recover {
        fs,
        src,
        roots,
        source: &source,
        job,
        keyer,
    };
    let recovered = target::recover(&rec, &mut tgt, &mut man, &mut warnings)?;
    let rules = WalkRules {
        excludes: &job.excludes,
        ci_match,
        keyer,
        fs: roots.fs,
        cloud_files: job.cloud_files,
    };
    let walk = walk::walk(src, &source, &rules, cancel)?;
    let fresh = man.is_fresh();
    let cx = DiffCtx {
        job,
        roots,
        fs,
        src,
        source: &source,
        keyer,
        keep: job.keep_versions || job.mode == Mode::Mirror || fresh,
        deletes: job.mode == Mode::Mirror && man.complete && !fresh,
    };
    let d = diff::diff(&cx, &walk, &tgt, &man, cancel)?;
    let manifest_files = man.files.len();
    if loaded.journal || recovered || !d.adopted.is_empty() {
        man.files.extend(d.adopted);
        manifest::save(fs, &roots.meta, &man)?;
        if loaded.journal {
            manifest::drop_journal(fs, &roots.meta, &job.id)?;
        }
    }
    warnings.extend(d.warnings);
    warnings.extend(walk.vault.iter().map(|rel| Warning {
        text: VAULT_LEFT_OUT.into(),
        rel: Some(rel.clone()),
    }));
    let totals = review::totals(&d.actions);
    let counts = Counts {
        mode: job.mode,
        fresh,
        mirrored: man.mirrored,
        source_files: walk.files.len(),
        target_files: tgt.files.len(),
        manifest_files,
        lost: d.lost,
    };
    let review = review::review(&counts, &totals);
    let needed = totals.copy_bytes + totals.update_bytes + d.conflict_bytes;
    review::check_space(fs, &roots.target, needed)?;
    Ok(Plan {
        job: job.id.clone(),
        actions: d.actions,
        totals,
        warnings,
        review,
    })
}
