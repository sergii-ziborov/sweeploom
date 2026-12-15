//! The rewrite of vault files on a drive that still hold Windows Hello slots: copies written
//! before the Vault job stripped them, and vault files an older folder job copied byte for byte.
//!
//! Each file that `prepare` changes is rewritten through the same yank-safe path as a new copy:
//! part file, `sync_all`, rename. The name stays, so retention and ordering do not change. A file
//! that cannot be rewritten stays as it was and is reported; the others go on. A rewrite is not a
//! secure erase: flash storage can keep the old bytes.
//!
//! Where it looks: the Vault job's `<meta>\vault` on every call; the archive tree and the folders
//! the caller names (the drive's sync folder) until a walk of them ended cleanly, which a small
//! marker in `<meta>` records. A folder that holds a live vault (`vault.slv.lock`, or a folder
//! the caller names as live) is never read or written: its vault is in use. Leftover part files
//! and case-rename temporaries of vault files are settled: renamed into place when they are the
//! only, whole copy without Hello data, deleted otherwise.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::archive;
use crate::fs::TargetFs;
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_keep;
use crate::vault_strip_walk::{Walk, settle_leftovers};

/// The marker that records a clean walk of the archive and the folders.
const MARKER: &str = "vault-strip.json";
/// Raised when the strip learns to find more: every drive is walked once more.
const MARKER_VERSION: u32 = 1;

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
    /// Leftover part files and case-rename temporaries of vault files that were deleted.
    pub parts_removed: usize,
    /// Of `parts_removed`, the ones that held Windows Hello data.
    pub parts_hello: usize,
    /// Leftovers renamed into place: their final file was missing and they were a whole vault
    /// file without Hello data (a yank during the rewrite's rename).
    pub parts_restored: usize,
    /// Folders left alone because they hold a live vault.
    pub skipped: Vec<String>,
    /// The archive and the folders were walked, not only `<meta>\vault`.
    pub walked: bool,
    /// The caller stopped the walk before its end.
    pub stopped: bool,
    /// Files left as they were, with the reason: (file name or path, text).
    pub failed: Vec<(String, String)>,
}

#[derive(Default, Deserialize, Serialize)]
struct Marker {
    version: u32,
    folders: Vec<String>,
}

/// Rewrite every vault file on the drive that `prepare` changes. `meta` is the drive's
/// `.sweeploom-sync`. Only an unreadable `<meta>\vault` is an error; one bad file is a `failed`
/// entry, and a folder that cannot be listed is skipped (the next arrival tries again).
pub fn strip_vault_copies(
    meta: &Path,
    scope: &StripScope<'_>,
    fs: &dyn TargetFs,
    prepare: PrepareVault<'_>,
) -> io::Result<StripReport> {
    let dir = meta.join("vault");
    let mut report = StripReport::default();
    for copy in vault_keep::list(fs, &dir)? {
        let path = dir.join(&copy.name);
        let one = fs
            .read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Ok((prepare(&bytes)?, bytes)));
        match one {
            Ok((prepared, bytes)) if prepared == bytes => report.unchanged += 1,
            Ok((prepared, _)) => match write(fs, &dir, &copy.name, &prepared) {
                Ok(()) => report.rewritten += 1,
                Err(e) => report.failed.push((copy.name, e.to_string())),
            },
            Err(text) => report.failed.push((copy.name, text)),
        }
    }
    settle_leftovers(fs, &dir, prepare, &mut report);
    let keys = folder_keys(meta, scope.folders);
    let mut marker = read_marker(fs, meta);
    if keys.iter().all(|key| marker.folders.contains(key)) {
        return Ok(report);
    }
    report.walked = true;
    let before = report.failed.len();
    let mut walk = Walk {
        fs,
        prepare,
        live: scope.live,
        cancel: scope.cancel,
        report: &mut report,
    };
    walk.tree(&archive::root(meta), false);
    for folder in scope.folders {
        walk.tree(folder, true);
    }
    // A drive without `<meta>` gets none made here.
    let clean = !report.stopped && report.failed.len() == before;
    if clean && fs.metadata(meta).is_ok_and(|m| m.is_dir) {
        marker.version = MARKER_VERSION;
        marker.folders.extend(keys);
        marker.folders.sort();
        marker.folders.dedup();
        // A marker that cannot be written only means the next arrival walks again.
        if let Ok(bytes) = serde_json::to_vec(&marker) {
            let _ = write(fs, meta, MARKER, &bytes);
        }
    }
    Ok(report)
}

/// The marker of an earlier clean walk, or an empty one when it is missing, unreadable or of
/// another version.
fn read_marker(fs: &dyn TargetFs, meta: &Path) -> Marker {
    fs.read(&meta.join(MARKER))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Marker>(&bytes).ok())
        .filter(|marker| marker.version == MARKER_VERSION)
        .unwrap_or_default()
}

/// The folders as the marker keeps them: relative to the drive when they are on it (the GUID
/// path differs between PCs), lower case. The archive always has the key "".
fn folder_keys(meta: &Path, folders: &[PathBuf]) -> Vec<String> {
    let drive = meta.parent().unwrap_or(meta);
    let mut keys = vec![String::new()];
    keys.extend(folders.iter().map(|folder| {
        let rel = folder.strip_prefix(drive).unwrap_or(folder);
        rel.to_string_lossy().replace('/', "\\").to_lowercase()
    }));
    keys
}
