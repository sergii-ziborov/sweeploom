//! Shared state of one run: context, counters, manifest flushes, failure classification.

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::clock::Stamp;
use crate::fold::Keyer;
use crate::fs::{TargetFs, WriteSync};
use crate::manifest::{self, ManEntry, Manifest};
use crate::report::{Outcome, Progress, RunHooks};
use crate::review::HEADROOM;
use crate::source::SourceFs;
use crate::types::{Job, Roots, Totals};
use crate::walk::RelPath;

/// Errors kept in a report.
pub(crate) const MAX_ERRORS: usize = 200;
const FLUSH_FILES: usize = 500;
const FLUSH_EVERY: Duration = Duration::from_secs(10);

/// What a run reads.
pub(crate) struct Cx<'a> {
    pub job: &'a Job,
    pub roots: &'a Roots,
    pub fs: &'a dyn TargetFs,
    pub src: &'a dyn SourceFs,
    pub source: PathBuf,
    pub hooks: &'a RunHooks<'a>,
    pub cancel: &'a AtomicBool,
    pub keyer: Keyer,
    /// Run start; names the archive folder and "(drive copy …)" files.
    pub stamp: Stamp,
    /// Effective `keep_versions`.
    pub keep: bool,
    /// Identity of the drive at the start.
    pub ident: Ident,
}

/// The drive as the run first saw it: `drive.json` bytes, and on Unix the meta folder's
/// `(st_dev, st_ino)`.
pub(crate) type Ident = (Option<Vec<u8>>, Option<(u64, u64)>);

/// Read the drive's identity.
pub(crate) fn identity(fs: &dyn TargetFs, roots: &Roots) -> Ident {
    (
        fs.read(&roots.meta.join("drive.json")).ok(),
        dev_ino(&roots.meta),
    )
}

#[cfg(unix)]
fn dev_ino(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn dev_ino(_path: &std::path::Path) -> Option<(u64, u64)> {
    None
}

/// Why an action failed.
pub(crate) enum Fail {
    /// The run stops here.
    Stop(Outcome),
    /// This file failed; the run goes on.
    File(String),
}

impl Cx<'_> {
    /// Turn an I/O error into a stop or a per-file failure.
    pub(crate) fn fail(&self, st: &St, e: &io::Error) -> Fail {
        if self.cancel.load(Ordering::Relaxed) {
            return Fail::Stop(Outcome::Cancelled);
        }
        if no_space(e) {
            let needed = st
                .bytes_total
                .saturating_sub(st.bytes_done)
                .saturating_add(HEADROOM);
            let free = self.fs.free_space(&self.roots.meta).unwrap_or(0);
            return Fail::Stop(Outcome::NoSpace { needed, free });
        }
        if device_gone(e)
            || (e.kind() == io::ErrorKind::NotFound && self.fs.metadata(&self.roots.meta).is_err())
        {
            return Fail::Stop(Outcome::DriveRemoved);
        }
        Fail::File(e.to_string())
    }
}

fn no_space(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::StorageFull
        || matches!(e.raw_os_error(), Some(39 | 112) if cfg!(windows))
}

/// `ERROR_NOT_READY`, `ERROR_DEV_NOT_EXIST`, `ERROR_NO_SUCH_DEVICE`, `ERROR_DEVICE_NOT_CONNECTED`.
fn device_gone(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(21 | 55 | 433 | 1167))
}

/// What the run has done so far.
pub(crate) struct St {
    pub man: Manifest,
    pub journal: Option<Box<dyn WriteSync>>,
    pub totals: Totals,
    pub archived: usize,
    pub errors: Vec<(RelPath, String)>,
    pub failed: usize,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    since_flush: usize,
    last_flush: SystemTime,
}

impl St {
    pub(crate) fn new(
        man: Manifest,
        files_total: usize,
        bytes_total: u64,
        now: SystemTime,
    ) -> Self {
        Self {
            man,
            journal: None,
            totals: Totals::default(),
            archived: 0,
            errors: Vec::new(),
            failed: 0,
            files_done: 0,
            files_total,
            bytes_done: 0,
            bytes_total,
            since_flush: 0,
            last_flush: now,
        }
    }

    /// Record a failed file (the first 200 are kept).
    pub(crate) fn error(&mut self, rel: RelPath, text: String) {
        self.failed += 1;
        if self.errors.len() < MAX_ERRORS {
            self.errors.push((rel, text));
        }
    }

    /// Record a placed file: manifest entry, journal line, progress, and a flush when due.
    pub(crate) fn placed(
        &mut self,
        cx: &Cx<'_>,
        rel: &RelPath,
        entry: ManEntry,
        bytes: u64,
    ) -> Result<(), Fail> {
        let key = cx.keyer.key(&rel.0);
        if let (Some(j), Some(line)) = (self.journal.as_mut(), manifest::journal_line(&key, &entry))
        {
            let wrote = j.write_all(line.as_bytes()).and_then(|()| j.flush());
            if let Err(e) = wrote {
                self.journal = None;
                if let Fail::Stop(o) = cx.fail(self, &e) {
                    return Err(Fail::Stop(o));
                }
            }
        }
        self.man.files.insert(key, entry);
        self.files_done += 1;
        self.bytes_done += bytes;
        self.progress(cx, Some(rel.clone()));
        self.since_flush += 1;
        let now = (cx.hooks.now)();
        let due = now.duration_since(self.last_flush).unwrap_or_default() >= FLUSH_EVERY;
        if self.since_flush >= FLUSH_FILES || due {
            self.flush(cx)?;
            self.since_flush = 0;
            self.last_flush = now;
        }
        Ok(())
    }

    /// Save the (incomplete) manifest; also re-check the drive identity.
    pub(crate) fn flush(&mut self, cx: &Cx<'_>) -> Result<(), Fail> {
        if identity(cx.fs, cx.roots) != cx.ident {
            return Err(Fail::Stop(Outcome::DriveRemoved));
        }
        manifest::save(cx.fs, &cx.roots.meta, &self.man).map_err(|e| match cx.fail(self, &e) {
            Fail::Stop(o) => Fail::Stop(o),
            Fail::File(t) => Fail::Stop(Outcome::Failed(format!(
                "Could not save the sync manifest: {t}"
            ))),
        })
    }

    /// Tell the caller where the run is.
    pub(crate) fn progress(&self, cx: &Cx<'_>, current: Option<RelPath>) {
        (cx.hooks.progress)(Progress {
            files_done: self.files_done,
            files_total: self.files_total,
            bytes_done: self.bytes_done,
            bytes_total: self.bytes_total,
            current,
        });
    }
}
