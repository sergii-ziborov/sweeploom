//! The walk of [`crate::strip_vault_copies`]: vault files found by name, live vault folders
//! left alone, and the leftovers of interrupted vault writes settled without losing a copy.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::archive::unnumbered;
use crate::fs::TargetFs;
use crate::names::{case_target, is_internal, is_vault_name, part_target};
use crate::report::PrepareVault;
use crate::vault_job::write;
use crate::vault_strip::StripReport;

/// The write lock of a vault folder. A folder that holds it is a vault in use.
const LOCK: &str = "vault.slv.lock";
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

/// A leftover whose final file exists is deleted. One whose final file is missing is renamed
/// into place when it is a whole vault file without Hello data (a yank during the rename of a
/// rewrite left only it), and deleted otherwise: it never became a file.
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
            if prepare(b).is_ok_and(|p| p == b) {
                match fs.rename(&path, &dir.join(target)) {
                    Ok(()) => report.parts_restored += 1,
                    Err(e) => report.failed.push((shown(dir, name), e.to_string())),
                }
                return;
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

/// One walk over folder trees.
pub(crate) struct Walk<'a, 'r> {
    pub fs: &'a dyn TargetFs,
    pub prepare: PrepareVault<'a>,
    pub live: &'a [std::path::PathBuf],
    pub cancel: &'a AtomicBool,
    pub report: &'r mut StripReport,
}

impl Walk<'_, '_> {
    /// Every vault file under `root` that parses as a vault header and holds what `prepare`
    /// removes is rewritten in place. A vault-named file that is not a vault file is left alone.
    /// With `guard_live`, a folder that holds a live vault is skipped with everything below it.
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
            let Ok(entries) = self.fs.read_dir(&dir) else {
                continue;
            };
            if guard_live && entries.iter().any(|e| e.name.eq_ignore_ascii_case(LOCK)) {
                self.report.skipped.push(dir.display().to_string());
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
                    self.rewrite(&dir, &entry.name);
                }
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

    fn rewrite(&mut self, dir: &Path, name: &str) {
        let report = &mut *self.report;
        let bytes = match self.fs.read(&dir.join(name)) {
            Ok(bytes) => bytes,
            // Settled just now: a leftover was renamed over it, or it was a leftover itself.
            Err(e) if e.kind() == io::ErrorKind::NotFound => return,
            Err(e) => return report.failed.push((shown(dir, name), e.to_string())),
        };
        let Ok(prepared) = (self.prepare)(&bytes) else {
            return;
        };
        if prepared == bytes {
            report.unchanged += 1;
            return;
        }
        match write(self.fs, dir, name, &prepared) {
            Ok(()) => report.rewritten += 1,
            Err(e) => report.failed.push((shown(dir, name), e.to_string())),
        }
    }
}

fn shown(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}
