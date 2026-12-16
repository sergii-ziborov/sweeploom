//! The rewrite of vault files on a drive that still hold Windows Hello slots: copies written
//! before the Vault job stripped them, and vault files an older folder job copied byte for byte.
//!
//! Each file that `prepare` changes is rewritten through the same yank-safe path as a new copy:
//! part file, `sync_all`, rename. The name stays, so retention and ordering do not change. A file
//! that cannot be rewritten stays as it was and is reported; the others go on. A rewrite is not a
//! secure erase: flash storage can keep the old bytes.
//!
//! Where it looks, on every call: the Vault job's `<meta>\vault`, the archive tree and the folders
//! the caller names (the drive's sync folder). The walk lists names only; it reads a file only
//! when its name is a vault file's. So a raw copy an older SweepLoom on another PC put on the
//! drive later, or a folder that stopped being live, is found on the next arrival. Listing is the
//! same cost a folder job pays for its target on every run. A small marker in `<meta>` keeps the
//! vault files a complete walk found clean (path, size, mtime): they are not read again while
//! they stay the same.
//!
//! One of this PC's live vault folders is never read or written. Every other folder that needs
//! work (a leftover of a vault write, or a vault file not recorded clean; `<meta>\vault` and
//! archive folders included) is worked on only while the strip holds its `vault.slv.lock`, taken exactly as the vault takes it
//! and held from listing the folder again through every read, prepare and rename there: a vault
//! process cannot commit to that folder meanwhile, so the strip never puts older bytes over a
//! newer commit. A lock another process holds is not waited for: that folder is left alone,
//! reported in `skipped`, and the walk is not complete (no marker). A lock file nobody holds is
//! only a file (an older folder job copied it) and stays; one the strip had to create is removed
//! again when it can be (on Windows, after the handle closes; elsewhere it is left, as the vault
//! leaves it). An empty `vault.slv.lock` can also stay behind after an interrupted strip: it is
//! harmless, the vault treats an existing lock file nobody holds as free. A folder whose vault
//! files the marker records clean at their present size and mtime, with no leftover, takes no
//! lock and is not written to, so a clean or write-protected drive is walked untouched. Leftover part files and case-rename temporaries of vault files are settled: a whole one
//! that is the only copy is renamed into place (and rewritten there without Hello data), the
//! others are deleted.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::archive;
use crate::fs::TargetFs;
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_keep;
use crate::vault_strip_lock::take;
use crate::vault_strip_settle::settle_leftovers;
use crate::vault_strip_walk::{Clean, Walk};

/// The marker that records the vault files a complete walk found clean.
const MARKER: &str = "vault-strip.json";
/// Raised when the strip learns to find more: every file is read once more.
const MARKER_VERSION: u32 = 2;

/// Where [`strip_vault_copies`] looks besides `<meta>\vault`, and what stops it.
pub struct StripScope<'a> {
    /// Folders walked for vault files by name: the drive's sync folder, so the targets of
    /// deleted or renamed jobs are found too.
    pub folders: &'a [PathBuf],
    /// Live vault folders of this PC: never read or written.
    pub live: &'a [PathBuf],
    /// Set by the caller to stop the walk; the marker is then not written.
    pub cancel: &'a AtomicBool,
}

/// What [`strip_vault_copies`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripReport {
    /// Files rewritten: they held something `prepare` removed.
    pub rewritten: usize,
    /// Files that were already as `prepare` makes them.
    pub unchanged: usize,
    /// Files not read: an earlier complete walk found them clean and they have not changed.
    pub known: usize,
    /// Leftover part files and case-rename temporaries of vault files that were deleted.
    pub parts_removed: usize,
    /// Leftovers that held Windows Hello data: deleted, or restored without it.
    pub parts_hello: usize,
    /// Leftovers renamed into place: their final file was missing and they were a whole vault
    /// file (a yank during a rename). One that held Hello data was then rewritten without it.
    pub parts_restored: usize,
    /// Folders left alone because they hold a live vault: one of this PC's, or one in use now.
    pub skipped: Vec<String>,
    /// Folders that could not be listed, with the reason: tried again on the next arrival.
    pub unlisted: Vec<(String, String)>,
    /// The walk reached every folder but this PC's live ones and every file was settled: only
    /// then does the marker record the clean files.
    pub complete: bool,
    /// The caller stopped the walk before its end.
    pub stopped: bool,
    /// Files left as they were, with the reason: (file name or path, text).
    pub failed: Vec<(String, String)>,
}

#[derive(Default, Deserialize, Serialize)]
struct Marker {
    version: u32,
    clean: Clean,
}

/// Rewrite every vault file on the drive that `prepare` changes. `meta` is the drive's
/// `.sweeploom-sync`. Only an unreadable `<meta>\vault` is an error; one bad file is a `failed`
/// entry, and a folder that cannot be listed is an `unlisted` one.
pub fn strip_vault_copies(
    meta: &Path,
    scope: &StripScope<'_>,
    fs: &dyn TargetFs,
    prepare: PrepareVault<'_>,
) -> io::Result<StripReport> {
    let mut report = StripReport::default();
    let copies_done = strip_job_copies(&meta.join("vault"), fs, prepare, &mut report)?;
    let before = report.failed.len();
    let known = read_marker(fs, meta);
    let mut walk = Walk {
        fs,
        prepare,
        live: scope.live,
        cancel: scope.cancel,
        report: &mut report,
        drive: meta.parent().unwrap_or(meta),
        known: &known.clean,
        seen: Clean::new(),
        incomplete: false,
    };
    walk.tree(&archive::root(meta), false);
    for folder in scope.folders {
        walk.tree(folder, true);
    }
    let Walk {
        seen, incomplete, ..
    } = walk;
    report.complete =
        copies_done && !incomplete && !report.stopped && report.failed.len() == before;
    // A drive without `<meta>` gets none made here. Unchanged marker bytes are not written again.
    if report.complete && fs.metadata(meta).is_ok_and(|m| m.is_dir) && seen != known.clean {
        let marker = Marker {
            version: MARKER_VERSION,
            clean: seen,
        };
        // A marker that cannot be written only means the next arrival reads the files again.
        if let Ok(bytes) = serde_json::to_vec(&marker) {
            let _ = write(fs, meta, MARKER, &bytes);
        }
    }
    Ok(report)
}

/// The Vault job's copies in `<meta>\vault`, under that folder's vault lock like every other
/// folder. `Ok(false)`: the lock is held elsewhere or could not be taken (reported); the copies
/// wait for the next arrival. A missing folder has nothing to strip.
fn strip_job_copies(
    dir: &Path,
    fs: &dyn TargetFs,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) -> io::Result<bool> {
    let shown = dir.display().to_string();
    let lock = match take(dir) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            report.skipped.push(shown);
            return Ok(false);
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(e) => {
            report.unlisted.push((shown, e.to_string()));
            return Ok(false);
        }
    };
    for copy in vault_keep::list(fs, dir)? {
        let one = fs
            .read(&dir.join(&copy.name))
            .map_err(|e| e.to_string())
            .and_then(|bytes| Ok((prepare(&bytes)?, bytes)));
        match one {
            Ok((prepared, bytes)) if prepared == bytes => report.unchanged += 1,
            Ok((prepared, _)) => match write(fs, dir, &copy.name, &prepared) {
                Ok(()) => report.rewritten += 1,
                Err(e) => report.failed.push((copy.name, e.to_string())),
            },
            Err(text) => report.failed.push((copy.name, text)),
        }
    }
    settle_leftovers(fs, dir, prepare, report);
    drop(lock);
    Ok(true)
}

/// The marker of an earlier complete walk, or an empty one when it is missing, unreadable or of
/// another version.
fn read_marker(fs: &dyn TargetFs, meta: &Path) -> Marker {
    fs.read(&meta.join(MARKER))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Marker>(&bytes).ok())
        .filter(|marker| marker.version == MARKER_VERSION)
        .unwrap_or_default()
}
