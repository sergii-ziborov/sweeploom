//! Relative paths and the source walk: no symlink follow, unreadable folders recorded, cloud-only
//! files skipped, names the target refuses skipped (B.4.1, B.4.6, B.4.8 #3 and #6).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::SyncError;
use crate::exclude::matches_exclude_ci;
use crate::fold::Keyer;
use crate::names::{component_problem, is_internal, is_vault_lock, is_vault_name};
use crate::source::{Kind, SourceFs, SrcEntry};
use crate::types::{SkipReason, TargetFsKind};

/// A path relative to a job root, with `/` separators and no leading slash.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RelPath(pub String);

impl RelPath {
    /// The last component.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// True when every component is a plain name: no empty part, `.`, `..`, `\`, `:` or NUL, so
    /// joining it to a root can never leave that root.
    #[must_use]
    pub fn is_safe(&self) -> bool {
        !self.0.is_empty()
            && self
                .0
                .split('/')
                .all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(['\\', ':', '\0']))
    }

    /// The containing folder, or `None` at the job root.
    #[must_use]
    pub fn parent(&self) -> Option<RelPath> {
        self.0.rfind('/').map(|i| RelPath(self.0[..i].to_owned()))
    }

    /// `dir/name`, or `name` at the root (`None`).
    pub(crate) fn child(dir: Option<&RelPath>, name: &str) -> RelPath {
        match dir {
            Some(d) => RelPath(format!("{}/{name}", d.0)),
            None => RelPath(name.to_owned()),
        }
    }

    /// `base` joined with each component. Refuses an unsafe path (B.4.8 #1).
    pub(crate) fn under(&self, base: &Path) -> io::Result<PathBuf> {
        if !self.is_safe() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsafe relative path",
            ));
        }
        let mut out = base.to_path_buf();
        for c in self.0.split('/') {
            out.push(c);
        }
        Ok(out)
    }
}

/// One source file to sync.
#[derive(Clone, Debug)]
pub(crate) struct SrcFile {
    pub rel: RelPath,
    pub size: u64,
    pub mtime: SystemTime,
}

/// What the walk found.
#[derive(Default)]
pub(crate) struct Walk {
    pub files: Vec<SrcFile>,
    /// Folders, parents before children.
    pub dirs: Vec<RelPath>,
    pub skips: Vec<(RelPath, SkipReason)>,
    /// Keys of every listed entry, skipped ones included: their copies are never deleted.
    pub keys: HashSet<String>,
    /// Keys of folders whose target subtree must never be deleted (unreadable, excluded, links).
    pub shields: Vec<String>,
    /// Vault files left out: a folder job never copies one (see `names::is_vault_name`).
    pub vault: Vec<RelPath>,
}

impl Walk {
    /// True when `key` is a shielded folder or lies under one.
    pub(crate) fn shielded(&self, key: &str) -> bool {
        self.shields.iter().any(|s| {
            key == s
                || (key.len() > s.len()
                    && key.starts_with(s.as_str())
                    && key.as_bytes()[s.len()] == b'/')
        })
    }
}

/// How the walk treats names.
pub(crate) struct WalkRules<'a> {
    pub excludes: &'a [String],
    pub ci_match: bool,
    pub keyer: Keyer,
    pub fs: TargetFsKind,
    pub cloud_files: bool,
}

const FAT32_MAX: u64 = 4 * 1024 * 1024 * 1024;

/// Walk `root`. A missing root is `SourceMissing`; an unreadable subfolder is a skip that
/// shields its target subtree.
pub(crate) fn walk(
    src: &dyn SourceFs,
    root: &Path,
    rules: &WalkRules<'_>,
    cancel: &AtomicBool,
) -> Result<Walk, SyncError> {
    let mut out = Walk::default();
    let mut stack: Vec<(PathBuf, Option<RelPath>)> = vec![(root.to_path_buf(), None)];
    while let Some((dir, rel)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(SyncError::Cancelled);
        }
        let list = match (src.list(&dir), &rel) {
            (Ok(list), _) => list,
            (Err(e), None) if e.kind() == io::ErrorKind::NotFound => {
                return Err(SyncError::SourceMissing);
            }
            (Err(e), None) => return Err(SyncError::Io(e)),
            (Err(e), Some(r)) => {
                out.shields.push(rules.keyer.key(&r.0));
                out.skips
                    .push((r.clone(), SkipReason::Unreadable(e.to_string())));
                continue;
            }
        };
        let mut sub = Vec::new();
        for e in list {
            if let Some(next) = one(&mut out, rules, rel.as_ref(), &e) {
                sub.push((dir.join(next.file_name()), Some(next)));
            }
        }
        stack.extend(sub.into_iter().rev());
    }
    out.dirs
        .sort_by(|a, b| depth(a).cmp(&depth(b)).then_with(|| a.cmp(b)));
    out.files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// Record one entry. Returns the folder to descend into, if any.
fn one(
    out: &mut Walk,
    rules: &WalkRules<'_>,
    dir: Option<&RelPath>,
    e: &SrcEntry,
) -> Option<RelPath> {
    let Some(name) = e.name.as_deref().filter(|n| name_ok(n, rules.fs)) else {
        let child = RelPath::child(dir, &e.shown);
        out.keys.insert(rules.keyer.key(&child.0));
        out.skips.push((child, SkipReason::NameInvalidOnTarget));
        return None;
    };
    if is_internal(name) {
        return None;
    }
    let child = RelPath::child(dir, name);
    let key = rules.keyer.key(&child.0);
    let is_dir = e.kind == Kind::Dir;
    if !out.keys.insert(key.clone()) {
        out.skips.push((child, SkipReason::CaseCollision));
        return None;
    }
    let reason = if matches_exclude_ci(rules.excludes, &child, is_dir, rules.ci_match) {
        Some(SkipReason::Excluded)
    } else if e.kind == Kind::Link {
        Some(SkipReason::Symlink)
    } else if !is_dir && is_vault_name(name) {
        out.vault.push(child.clone());
        Some(SkipReason::Excluded)
    } else if !is_dir && is_vault_lock(name) {
        // Left out without a preview line: it holds no data, the vault file next to it has one.
        Some(SkipReason::Excluded)
    } else if e.cloud && !rules.cloud_files && !is_dir {
        Some(SkipReason::CloudOnly)
    } else if !is_dir && rules.fs == TargetFsKind::Fat32 && e.size >= FAT32_MAX {
        Some(SkipReason::TooLargeForFs)
    } else {
        None
    };
    if let Some(reason) = reason {
        if is_dir || e.kind == Kind::Link {
            out.shields.push(key);
        }
        out.skips.push((child, reason));
        return None;
    }
    if is_dir {
        out.dirs.push(child.clone());
        return Some(child);
    }
    out.files.push(SrcFile {
        rel: child,
        size: e.size,
        mtime: e.mtime,
    });
    None
}

/// Valid on the target: Windows rules, except a case-sensitive non-Windows target (`Other` off
/// Windows) refuses only separators and NUL.
fn name_ok(name: &str, fs: TargetFsKind) -> bool {
    let plain = RelPath(name.to_owned()).is_safe() && !name.contains('/');
    if fs == TargetFsKind::Other && !cfg!(windows) {
        return plain;
    }
    plain && component_problem(name).is_none()
}

fn depth(rel: &RelPath) -> usize {
    rel.0.matches('/').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_is_the_last_component() {
        assert_eq!(RelPath("a/b/c.txt".into()).file_name(), "c.txt");
        assert_eq!(RelPath("c.txt".into()).file_name(), "c.txt");
        assert_eq!(RelPath(String::new()).file_name(), "");
    }

    #[test]
    fn unsafe_relative_paths_never_join() {
        for bad in ["", "..", "a/../b", "/a", "a//b", "C:/x", "a\\..\\b", "./a"] {
            let rel = RelPath(bad.into());
            assert!(!rel.is_safe(), "{bad:?}");
            assert!(rel.under(Path::new("root")).is_err(), "{bad:?}");
        }
        let ok = RelPath("a/b c/d.txt".into());
        let joined = Path::new("root").join("a").join("b c").join("d.txt");
        assert_eq!(ok.under(Path::new("root")).unwrap(), joined);
        assert_eq!(ok.parent(), Some(RelPath("a/b c".into())));
        assert_eq!(RelPath("x".into()).parent(), None);
    }

    #[test]
    fn names_the_target_refuses() {
        assert!(name_ok("a.txt", TargetFsKind::ExFat));
        assert!(!name_ok("a:b", TargetFsKind::Ntfs));
        assert!(!name_ok("x.", TargetFsKind::Fat32));
        assert!(!name_ok("CON", TargetFsKind::ExFat));
        assert!(!name_ok("..", TargetFsKind::Other));
    }
}
