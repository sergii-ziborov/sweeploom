//! Source × target × manifest, joined on case-folded keys (B.4.1-B.4.4, B.4.8 #2, #6, #13, #14).

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::SyncError;
use crate::clock::{from_ns, same_mtime, to_ns};
use crate::fold::{DirCase, Keyer};
use crate::fs::TargetFs;
use crate::hash;
use crate::manifest::{ManEntry, Manifest, Origin};
use crate::source::SourceFs;
use crate::target::{Target, TgtFile};
use crate::types::{Action, ConflictRule, Job, Roots, SkipReason, Warning};
use crate::walk::{RelPath, SrcFile, Walk};

/// What the diff reads.
pub(crate) struct DiffCtx<'a> {
    pub job: &'a Job,
    pub roots: &'a Roots,
    pub fs: &'a dyn TargetFs,
    pub src: &'a dyn SourceFs,
    pub source: &'a Path,
    pub keyer: Keyer,
    /// Effective `keep_versions` (forced for Mirror and a fresh manifest).
    pub keep: bool,
    /// Mirror with a complete manifest at the start (B.4.8 #5).
    pub deletes: bool,
}

/// The diff's result.
#[derive(Default)]
pub(crate) struct Diff {
    pub actions: Vec<Action>,
    pub warnings: Vec<Warning>,
    /// Target files found equal to the source: manifest entries to record, nothing to write.
    pub adopted: Vec<(String, ManEntry)>,
    /// Bytes the conflicts copy.
    pub conflict_bytes: u64,
    /// Manifest entries whose source file is gone.
    pub lost: usize,
}

/// Compute the actions.
pub(crate) fn diff(
    cx: &DiffCtx<'_>,
    walk: &Walk,
    tgt: &Target,
    man: &Manifest,
    cancel: &AtomicBool,
) -> Result<Diff, SyncError> {
    let k = cx.keyer;
    let tfiles: HashMap<String, &TgtFile> =
        tgt.files.iter().map(|f| (k.key(&f.rel.0), f)).collect();
    let tdirs: HashMap<String, &RelPath> = tgt.dirs.iter().map(|d| (k.key(&d.0), d)).collect();
    let mut d = Diff::default();
    for dir in &walk.dirs {
        match tdirs.get(&k.key(&dir.0)) {
            Some(t) if t.file_name() != dir.file_name() => d.actions.push(Action::CaseRename {
                from: RelPath::child(dir.parent().as_ref(), t.file_name()),
                to: dir.clone(),
            }),
            Some(_) => {}
            None => d.actions.push(Action::MkDir { rel: dir.clone() }),
        }
    }
    for (i, f) in walk.files.iter().enumerate() {
        if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return Err(SyncError::Cancelled);
        }
        let key = k.key(&f.rel.0);
        if tdirs.contains_key(&key) {
            let why = "a folder on the drive has this name".to_owned();
            d.actions.push(Action::Skip {
                rel: f.rel.clone(),
                reason: SkipReason::Unreadable(why),
            });
            continue;
        }
        let t = tfiles.get(&key).copied();
        if let Some(t) = t.filter(|t| t.rel.file_name() != f.rel.file_name()) {
            d.actions.push(Action::CaseRename {
                from: RelPath::child(f.rel.parent().as_ref(), t.rel.file_name()),
                to: f.rel.clone(),
            });
        }
        classify(cx, &mut d, f, t, man.files.get(&key), key)?;
    }
    for (rel, reason) in &walk.skips {
        d.actions.push(Action::Skip {
            rel: rel.clone(),
            reason: reason.clone(),
        });
    }
    d.lost = man
        .files
        .keys()
        .filter(|key| !walk.keys.contains(*key))
        .count();
    if cx.deletes {
        let case = DirCase::new(k, &walk.dirs);
        for t in &tgt.files {
            let key = k.key(&t.rel.0);
            if !walk.keys.contains(&key) && !walk.shielded(&key) {
                d.actions.push(Action::Delete {
                    rel: case.rebase(&t.rel),
                });
            }
        }
    }
    Ok(d)
}

fn classify(
    cx: &DiffCtx<'_>,
    d: &mut Diff,
    f: &SrcFile,
    t: Option<&TgtFile>,
    m: Option<&ManEntry>,
    key: String,
) -> io::Result<()> {
    let Some(t) = t else {
        d.actions.push(Action::Copy {
            rel: f.rel.clone(),
            size: f.size,
            mtime: f.mtime,
        });
        return Ok(());
    };
    let Some(m) = m.filter(|m| m.origin == Origin::Sync) else {
        // B.4.4: a file SweepLoom did not write is adopted when equal, else a conflict.
        match equal(cx, f, t)? {
            Some(entry) => d.adopted.push((key, entry)),
            None => conflict(cx, d, f),
        }
        return Ok(());
    };
    let src_same = f.size == m.src.0 && to_ns(f.mtime) == m.src.1;
    if dst_same(cx, t, m)? {
        if !src_same {
            let (rel, size, mtime) = (f.rel.clone(), f.size, f.mtime);
            d.actions.push(Action::Update {
                rel,
                size,
                mtime,
                archive: cx.keep,
            });
        }
        return Ok(());
    }
    match equal(cx, f, t)? {
        Some(entry) => d.adopted.push((key, entry)),
        None if src_same => d.warnings.push(Warning {
            text: "Changed on the drive; left as it is".into(),
            rel: Some(f.rel.clone()),
        }),
        None => conflict(cx, d, f),
    }
    Ok(())
}

fn conflict(cx: &DiffCtx<'_>, d: &mut Diff, f: &SrcFile) {
    if cx.job.conflict != ConflictRule::Skip {
        d.conflict_bytes += f.size;
    }
    d.actions.push(Action::Conflict {
        rel: f.rel.clone(),
        resolution: cx.job.conflict,
    });
}

/// The target still holds SweepLoom's last copy (B.4.1 tolerances, then the hash if recorded).
fn dst_same(cx: &DiffCtx<'_>, t: &TgtFile, m: &ManEntry) -> io::Result<bool> {
    if t.meta.size != m.dst.0 {
        return Ok(false);
    }
    if same_mtime(t.meta.mtime, from_ns(m.dst.1), cx.roots.fs) {
        return Ok(true);
    }
    match &m.sha256 {
        Some(sha) => Ok(&target_hash(cx, &t.rel)? == sha),
        None => Ok(false),
    }
}

/// The target already equals the source (B.4.3): the manifest entry to record, if so.
fn equal(cx: &DiffCtx<'_>, f: &SrcFile, t: &TgtFile) -> io::Result<Option<ManEntry>> {
    if t.meta.size != f.size {
        return Ok(None);
    }
    let mut sha = None;
    if !same_mtime(t.meta.mtime, f.mtime, cx.roots.fs) {
        if !cx.job.verify {
            return Ok(None);
        }
        let theirs = target_hash(cx, &t.rel)?;
        let ours = hash::of_reader(cx.src.open(&f.rel.under(cx.source)?)?)?;
        if theirs != ours {
            return Ok(None);
        }
        sha = Some(ours);
    }
    Ok(Some(ManEntry {
        src: (f.size, to_ns(f.mtime)),
        dst: (t.meta.size, to_ns(t.meta.mtime)),
        sha256: sha,
        origin: Origin::Sync,
    }))
}

fn target_hash(cx: &DiffCtx<'_>, rel: &RelPath) -> io::Result<String> {
    hash::of_reader(cx.fs.open_read(&rel.under(&cx.roots.target)?)?)
}
