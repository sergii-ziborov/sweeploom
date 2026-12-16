//! The walk of [`crate::strip_vault_copies`]: vault files found by name, live vault folders
//! left alone, every other folder with vault files worked on under its vault lock, and the
//! leftovers of interrupted vault writes settled ([`crate::vault_strip_settle`]).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::archive::unnumbered;
use crate::clock::to_ns;
use crate::fs::{Entry, TargetFs};
use crate::names::{is_internal, is_vault_name};
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_strip::StripReport;
use crate::vault_strip_lock::{FolderLock, take};
use crate::vault_strip_settle::{leftover_target, settle};

/// Vault files found clean: path relative to the drive → (size, mtime in ns).
pub(crate) type Clean = BTreeMap<String, (u64, i64)>;

/// The string fields every vault header has, whatever its version.
const HEADER_FIELDS: [&str; 5] = ["salt", "dek_nonce", "dek", "body_nonce", "body"];

/// A vault file's name, also with the ` (2)` an archive adds when a name is taken.
pub(crate) fn is_vault_file_name(name: &str) -> bool {
    is_vault_name(unnumbered(name))
}

/// True when `bytes` are a whole vault header without Hello data: the file can stand as a copy.
/// The same rule as the vault's own drive copy, for callers that have no `prepare`.
pub(crate) fn clean_vault_header(bytes: &[u8]) -> bool {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let looks = HEADER_FIELDS
        .iter()
        .all(|key| map.get(*key).is_some_and(Value::is_string));
    looks && !holds_hello(&map)
}

fn holds_hello(map: &Map<String, Value>) -> bool {
    match map.get("hello") {
        None | Some(Value::Null) => false,
        Some(Value::Array(slots)) => !slots.is_empty(),
        Some(_) => true,
    }
}

/// One walk over folder trees.
pub(crate) struct Walk<'a, 'r> {
    pub fs: &'a dyn TargetFs,
    pub prepare: PrepareVault<'a>,
    pub live: &'a [PathBuf],
    pub cancel: &'a AtomicBool,
    pub report: &'r mut StripReport,
    /// The drive's root: the keys of [`Clean`] are relative to it.
    pub drive: &'a Path,
    /// Vault files an earlier complete walk found clean: not read again while unchanged.
    pub known: &'a Clean,
    /// Vault files this walk found clean.
    pub seen: Clean,
    /// A folder was left alone that is not one of this PC's live folders: a vault in use right
    /// now, or a folder that could not be listed. The walk is then not complete.
    pub incomplete: bool,
}

impl Walk<'_, '_> {
    /// Every vault file under `root` that parses as a vault header and holds what `prepare`
    /// removes is rewritten in place. A vault-named file that is not a vault file is left alone.
    /// With `guard_live`, one of this PC's live folders is skipped with everything below it.
    ///
    /// A folder that needs work (a leftover of a vault write, or a vault file not recorded clean
    /// at its present size and mtime) is worked on only under its vault lock ([`take`]), held
    /// from a second listing through every read, prepare and rename of that folder, so no vault
    /// commit lands in between. A lock someone else holds, or one that cannot be created, skips
    /// the folder with everything below it and keeps the walk incomplete. A folder whose vault
    /// files are all recorded clean takes no lock and writes nothing: a drive that is already
    /// clean (or write-protected) is walked without touching it.
    pub(crate) fn tree(&mut self, root: &Path, guard_live: bool) {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if self.cancel.load(Ordering::Relaxed) {
                self.report.stopped = true;
                return;
            }
            if guard_live && self.is_live(&dir) {
                self.report.skipped.push(dir.display().to_string());
                continue;
            }
            let Some(mut entries) = self.list(&dir) else {
                continue;
            };
            let mut lock = None;
            if entries.iter().any(|entry| self.needs_work(&dir, entry)) {
                match self.lock(&dir) {
                    // Listed again under the lock: what a vault committed before it counts.
                    Some(held) => lock = Some(held),
                    None => continue,
                }
                let Some(again) = self.list(&dir) else {
                    continue;
                };
                entries = again;
            }
            for entry in entries {
                if entry.meta.is_dir {
                    if !is_internal(&entry.name) {
                        stack.push(dir.join(&entry.name));
                    }
                    continue;
                }
                settle(self.fs, &dir, &entry.name, self.prepare, self.report);
                if is_vault_file_name(&entry.name) {
                    self.check(&dir, &entry);
                }
            }
            drop(lock);
        }
    }

    /// The folder's entries; `None` when it is gone or cannot be listed (reported).
    fn list(&mut self, dir: &Path) -> Option<Vec<Entry>> {
        match self.fs.read_dir(dir) {
            Ok(entries) => Some(entries),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                self.unlisted(dir, &e);
                None
            }
        }
    }

    fn unlisted(&mut self, dir: &Path, e: &io::Error) {
        self.incomplete = true;
        let shown = dir.display().to_string();
        self.report.unlisted.push((shown, e.to_string()));
    }

    /// The folder's vault lock, or `None` when it is held elsewhere or cannot be taken (both
    /// reported: the walk is then not complete).
    fn lock(&mut self, dir: &Path) -> Option<FolderLock> {
        match take(dir) {
            Ok(Some(lock)) => Some(lock),
            Ok(None) => {
                self.incomplete = true;
                self.report.skipped.push(dir.display().to_string());
                None
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                self.unlisted(dir, &e);
                None
            }
        }
    }

    fn is_live(&self, dir: &Path) -> bool {
        let key = |path: &Path| {
            let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
            text.trim_end_matches('\\').to_owned()
        };
        let dir = key(dir);
        self.live.iter().any(|live| key(live) == dir)
    }

    /// The marker key of a file and its present (size, mtime in ns).
    fn stamp(&self, dir: &Path, entry: &Entry) -> (String, (u64, i64)) {
        let path = dir.join(&entry.name);
        let rel = path.strip_prefix(self.drive).unwrap_or(&path);
        let key = rel.to_string_lossy().replace('/', "\\");
        (key, (entry.meta.size, to_ns(entry.meta.mtime)))
    }

    /// True when the entry is something the strip may read, settle or rewrite: a leftover of a
    /// vault write, or a vault file an earlier complete walk did not find clean as it is now.
    /// Decided from the listing alone, without the lock.
    fn needs_work(&self, dir: &Path, entry: &Entry) -> bool {
        let name = entry.name.as_str();
        if entry.meta.is_dir {
            return false;
        }
        if leftover_target(name).is_some() {
            return true;
        }
        if !is_vault_file_name(name) {
            return false;
        }
        let (key, stamp) = self.stamp(dir, entry);
        self.known.get(&key) != Some(&stamp)
    }

    /// Skip a file an earlier walk found clean and that has not changed since; check the rest.
    fn check(&mut self, dir: &Path, entry: &Entry) {
        let path = dir.join(&entry.name);
        let (key, stamp) = self.stamp(dir, entry);
        if self.known.get(&key) == Some(&stamp) {
            self.report.known += 1;
            self.seen.insert(key, stamp);
            return;
        }
        let stamp = match self.rewrite(dir, &entry.name) {
            Some(false) => Some(stamp),
            Some(true) => (self.fs.metadata(&path).ok()).map(|m| (m.size, to_ns(m.mtime))),
            None => None,
        };
        if let Some(stamp) = stamp {
            self.seen.insert(key, stamp);
        }
    }

    /// `Some(true)` when rewritten, `Some(false)` when already clean, `None` otherwise.
    fn rewrite(&mut self, dir: &Path, name: &str) -> Option<bool> {
        let report = &mut *self.report;
        let bytes = match self.fs.read(&dir.join(name)) {
            Ok(bytes) => bytes,
            // Settled just now: a leftover was renamed over it, or it was a leftover itself.
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) => {
                report.failed.push((shown(dir, name), e.to_string()));
                return None;
            }
        };
        let prepared = (self.prepare)(&bytes).ok()?;
        if prepared == bytes {
            report.unchanged += 1;
            return Some(false);
        }
        match write(self.fs, dir, name, &prepared) {
            Ok(()) => {
                report.rewritten += 1;
                Some(true)
            }
            Err(e) => {
                report.failed.push((shown(dir, name), e.to_string()));
                None
            }
        }
    }
}

pub(crate) fn shown(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}
