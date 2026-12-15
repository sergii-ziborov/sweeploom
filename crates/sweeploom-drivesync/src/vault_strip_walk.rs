//! The walk of [`crate::strip_vault_copies`]: vault files found by name, live vault folders
//! left alone, and the leftovers of interrupted vault writes settled without losing a copy.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::archive::unnumbered;
use crate::clock::to_ns;
use crate::fs::{Entry, TargetFs};
use crate::names::{case_target, is_internal, is_vault_lock, is_vault_name, part_target};
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_strip::StripReport;
use crate::vault_strip_lock::lock_held;

/// Vault files found clean: path relative to the drive → (size, mtime in ns).
pub(crate) type Clean = BTreeMap<String, (u64, i64)>;

/// The string fields every vault header has, whatever its version.
const HEADER_FIELDS: [&str; 5] = ["salt", "dek_nonce", "dek", "body_nonce", "body"];

/// A vault file's name, also with the ` (2)` an archive adds when a name is taken.
pub(crate) fn is_vault_file_name(name: &str) -> bool {
    is_vault_name(unnumbered(name))
}

/// The final name of a leftover part file or case-rename temporary of a vault file.
fn leftover_target(name: &str) -> Option<&str> {
    part_target(name)
        .or_else(|| case_target(name))
        .filter(|target| is_vault_file_name(target))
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

/// True when `bytes` held Windows Hello data. A file `prepare` refuses (a write cut short) counts
/// when it still names the `hello` field; one that could not be read counts too.
fn held_hello(bytes: Option<&[u8]>, prepare: PrepareVault<'_>) -> bool {
    let Some(bytes) = bytes else {
        return true;
    };
    match prepare(bytes) {
        Ok(prepared) => prepared != bytes,
        Err(_) => bytes.windows(7).any(|w| w == b"\"hello\""),
    }
}

/// Settle every leftover of a vault write in `dir`.
pub(crate) fn settle_leftovers(
    fs: &dyn TargetFs,
    dir: &Path,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) {
    for entry in fs.read_dir(dir).unwrap_or_default() {
        if !entry.meta.is_dir {
            settle(fs, dir, &entry.name, prepare, report);
        }
    }
}

/// A leftover whose final file exists is deleted. One whose final file is missing may be the
/// only copy: when it is a whole vault file it is renamed into place and, if it held Hello
/// data, rewritten there without it. Any other one never became a file and is deleted.
fn settle(
    fs: &dyn TargetFs,
    dir: &Path,
    name: &str,
    prepare: PrepareVault<'_>,
    report: &mut StripReport,
) {
    let Some(target) = leftover_target(name) else {
        return;
    };
    let path = dir.join(name);
    let bytes = fs.read(&path).ok();
    match fs.metadata(&dir.join(target)) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // It may be the only copy: one that cannot be read is left for the next arrival.
            let Some(b) = bytes.as_deref() else {
                let text = "the leftover could not be read".to_owned();
                return report.failed.push((shown(dir, name), text));
            };
            if let Ok(prepared) = prepare(b) {
                return restore(fs, dir, name, target, prepared != b, &prepared, report);
            }
        }
        Err(e) => return report.failed.push((shown(dir, name), e.to_string())),
    }
    match fs.remove_file(&path) {
        Ok(()) => {
            report.parts_removed += 1;
            if held_hello(bytes.as_deref(), prepare) {
                report.parts_hello += 1;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => report.failed.push((shown(dir, name), e.to_string())),
    }
}

/// Rename the only copy into place first (one atomic step, nothing lost), then rewrite it there
/// through the part file path when it held Hello data. A cut rewrite leaves the final file and a
/// part file: the next arrival deletes the part file and rewrites the final file.
fn restore(
    fs: &dyn TargetFs,
    dir: &Path,
    name: &str,
    target: &str,
    hello: bool,
    prepared: &[u8],
    report: &mut StripReport,
) {
    if let Err(e) = fs.rename(&dir.join(name), &dir.join(target)) {
        return report.failed.push((shown(dir, name), e.to_string()));
    }
    report.parts_restored += 1;
    if hello {
        report.parts_hello += 1;
        if let Err(e) = write(fs, dir, target, prepared) {
            report.failed.push((shown(dir, target), e.to_string()));
        }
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
    /// With `guard_live`, a live vault folder is skipped with everything below it: one of this
    /// PC's live folders, or one whose `vault.slv.lock` is held right now.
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
            let entries = match self.fs.read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    self.unlisted(&dir, &e);
                    continue;
                }
            };
            if guard_live && self.in_use(&dir, &entries) {
                continue;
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
        }
    }

    fn unlisted(&mut self, dir: &Path, e: &io::Error) {
        self.incomplete = true;
        let shown = dir.display().to_string();
        self.report.unlisted.push((shown, e.to_string()));
    }

    /// True when the folder's vault lock is held right now (or cannot be checked).
    fn in_use(&mut self, dir: &Path, entries: &[Entry]) -> bool {
        let Some(lock) = entries
            .iter()
            .find(|e| !e.meta.is_dir && is_vault_lock(&e.name))
        else {
            return false;
        };
        match lock_held(&dir.join(&lock.name)) {
            Ok(false) => false,
            Ok(true) => {
                self.incomplete = true;
                self.report.skipped.push(dir.display().to_string());
                true
            }
            Err(e) => {
                self.unlisted(dir, &e);
                true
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

    /// Skip a file an earlier walk found clean and that has not changed since; check the rest.
    fn check(&mut self, dir: &Path, entry: &Entry) {
        let path = dir.join(&entry.name);
        let rel = path.strip_prefix(self.drive).unwrap_or(&path);
        let key = rel.to_string_lossy().replace('/', "\\");
        let stamp = (entry.meta.size, to_ns(entry.meta.mtime));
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

fn shown(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}
