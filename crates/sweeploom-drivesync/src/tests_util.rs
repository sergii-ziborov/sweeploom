//! Test fixtures: temp source and "volume" folders, a flaky target file system that wraps
//! `StdFs`, and a source double.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::fs::{Meta, TargetFs};
use crate::report::{Progress, RunHooks, RunReport};
use crate::source::{RealSource, SourceFs, SrcEntry};
use crate::types::{ConflictRule, Job, Mode, Plan, Roots, Source, TargetFsKind};
use crate::{SyncError, plan, run};

/// A fixed time `secs` after a base, for deterministic mtimes.
pub(crate) fn t(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_765_000_000 + secs)
}

/// A temp source folder and a temp "volume" with `Sync/Work` and `.sweeploom-sync`.
pub(crate) struct Fx {
    pub _dir: tempfile::TempDir,
    pub src: PathBuf,
    pub vol: PathBuf,
    pub roots: Roots,
}

pub(crate) fn fx(kind: TargetFsKind) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let vol = dir.path().join("vol");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(vol.join(".sweeploom-sync")).unwrap();
    let roots = Roots {
        source: src.clone(),
        target: vol.join("Sync").join("Work"),
        meta: vol.join(".sweeploom-sync"),
        case_insensitive: cfg!(windows),
        fs: kind,
    };
    Fx {
        _dir: dir,
        src,
        vol,
        roots,
    }
}

fn join(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, c| p.join(c))
}

fn write_at(path: &Path, bytes: &[u8], when: SystemTime) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

impl Fx {
    pub(crate) fn job(&self, mode: Mode) -> Job {
        Job {
            id: "j-work".into(),
            name: "Work".into(),
            source: Source::Folder(self.src.clone()),
            target: "Work".into(),
            mode,
            excludes: Vec::new(),
            conflict: ConflictRule::KeepBoth,
            keep_versions: true,
            verify: false,
            enabled: true,
            cloud_files: false,
        }
    }

    /// Write a source file with mtime `t(secs)`.
    pub(crate) fn put(&self, rel: &str, bytes: &[u8], secs: u64) {
        write_at(&join(&self.src, rel), bytes, t(secs));
    }

    /// Write a target file with mtime `t(secs)`.
    pub(crate) fn put_target(&self, rel: &str, bytes: &[u8], secs: u64) {
        write_at(&join(&self.roots.target, rel), bytes, t(secs));
    }

    pub(crate) fn target(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(join(&self.roots.target, rel)).ok()
    }

    /// Names in one target folder ("" = the job folder), sorted.
    pub(crate) fn names(&self, rel: &str) -> Vec<String> {
        let dir = if rel.is_empty() {
            self.roots.target.clone()
        } else {
            join(&self.roots.target, rel)
        };
        let mut out: Vec<String> = fs::read_dir(dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    /// Every archived file as (`<stamp>/<job>/<rel>`, bytes).
    pub(crate) fn archived(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![(self.roots.meta.join("archive"), String::new())];
        while let Some((dir, rel)) = stack.pop() {
            let Ok(list) = fs::read_dir(&dir) else {
                continue;
            };
            for e in list {
                let e = e.unwrap();
                let name = e.file_name().to_string_lossy().into_owned();
                let child = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                if e.file_type().unwrap().is_dir() {
                    stack.push((e.path(), child));
                } else {
                    out.push((child, fs::read(e.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    pub(crate) fn plan(&self, job: &Job, fs: &dyn TargetFs) -> Result<Plan, SyncError> {
        plan::plan_with(job, &self.roots, fs, &RealSource, &AtomicBool::new(false))
    }

    /// Plan, then run that plan.
    pub(crate) fn sync(&self, job: &Job, fs: &dyn TargetFs) -> (Plan, RunReport) {
        let p = self.plan(job, fs).unwrap();
        let r = run_with_hooks(&p, job, &self.roots, fs, &RealSource, &|_| {});
        (p, r)
    }
}

/// The fixed clock of test runs (so time-based manifest flushes never interfere).
pub(crate) fn now() -> SystemTime {
    t(100_000)
}

/// Run with the fixed clock and a progress callback.
pub(crate) fn run_with_hooks(
    p: &Plan,
    job: &Job,
    roots: &Roots,
    fs: &dyn TargetFs,
    src: &dyn SourceFs,
    progress: &dyn Fn(Progress),
) -> RunReport {
    let hooks = RunHooks {
        progress,
        verify_vault: None,
        prepare_vault: None,
        now: &now,
    };
    run::run_with(p, job, roots, fs, src, &hooks, &AtomicBool::new(false)).unwrap()
}

/// A `StdFs` that can fail: swap the volume (every later op is `NotFound`), fail a write after
/// N bytes, split `replace_with_backup` (yank between its two renames), shift mtimes, report a
/// given free space. Records every path it changes.
#[derive(Default)]
pub(crate) struct FlakyFs {
    pub swap_after_ops: Option<usize>,
    pub swap_after_places: Option<usize>,
    pub fail_write_after: Option<u64>,
    pub write_error: Option<io::ErrorKind>,
    pub split_replace: bool,
    pub mtime_shift: u64,
    pub free: Option<u64>,
    pub changed: Mutex<Vec<PathBuf>>,
    pub(crate) ops: AtomicUsize,
    pub(crate) places: AtomicUsize,
    pub(crate) swapped: AtomicBool,
    pub(crate) written: Arc<AtomicU64>,
}

impl FlakyFs {
    pub(crate) fn swap(&self) {
        self.swapped.store(true, Ordering::SeqCst);
    }

    pub(crate) fn gate(&self) -> io::Result<()> {
        let n = self.ops.fetch_add(1, Ordering::SeqCst) + 1;
        if self.swap_after_ops.is_some_and(|max| n > max) {
            self.swap();
        }
        if self.swapped.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(())
    }

    pub(crate) fn note(&self, paths: &[&Path]) {
        self.changed
            .lock()
            .unwrap()
            .extend(paths.iter().map(|p| p.to_path_buf()));
    }

    pub(crate) fn shift(&self, mut m: Meta) -> Meta {
        m.mtime += Duration::from_secs(self.mtime_shift);
        m
    }
}

/// A source whose cloud attributes and vault reads are scripted.
pub(crate) struct FakeSource {
    /// File names reported as cloud-only placeholders.
    pub cloud: Vec<String>,
    /// After the first `read_all`, reads return these bytes (a file that changes meanwhile).
    pub later: Option<Vec<u8>>,
    pub reads: AtomicUsize,
    /// Files (name, size) added to the listing of the fixture's `src` folder; never opened.
    pub extra: Vec<(String, u64)>,
    /// Folder names whose listing fails with "access denied".
    pub deny: Vec<String>,
}

impl FakeSource {
    pub(crate) fn new() -> Self {
        Self {
            cloud: Vec::new(),
            later: None,
            reads: AtomicUsize::new(0),
            extra: Vec::new(),
            deny: Vec::new(),
        }
    }
}

impl SourceFs for FakeSource {
    fn list(&self, dir: &Path) -> io::Result<Vec<SrcEntry>> {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.deny.contains(&name) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut list = RealSource.list(dir)?;
        for e in &mut list {
            e.cloud = self.cloud.contains(&e.shown);
        }
        if name == "src" {
            for (n, size) in &self.extra {
                list.push(SrcEntry {
                    name: Some(n.clone()),
                    shown: n.clone(),
                    kind: crate::source::Kind::File,
                    size: *size,
                    mtime: t(1),
                    cloud: false,
                });
            }
            list.sort_by(|a, b| a.shown.cmp(&b.shown));
        }
        Ok(list)
    }
    fn stat(&self, path: &Path) -> io::Result<Meta> {
        RealSource.stat(path)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        RealSource.open(path)
    }
    fn canonical(&self, path: &Path) -> PathBuf {
        RealSource.canonical(path)
    }
    fn read_all(&self, path: &Path) -> io::Result<Vec<u8>> {
        let n = self.reads.fetch_add(1, Ordering::SeqCst);
        match (&self.later, n) {
            (Some(later), 1..) => Ok(later.clone()),
            _ => fs::read(path),
        }
    }
}
