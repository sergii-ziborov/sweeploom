//! Which folders of a project hold lockfiles: the project folder itself and
//! its members (the `frontend/` of a monorepo, the crates of a workspace).
//!
//! One `read_dir` per folder. A name is looked at only when it is on the
//! allow-list; nothing else in a folder is opened or read. Links, cloud
//! placeholders, hidden folders and generated or dependency folders are not
//! entered.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use super::read::is_placeholder;

/// How far below the project folder members are looked for.
pub(super) const MAX_DEPTH: usize = 6;
/// Folders listed for one project before the walk stops.
pub(super) const MAX_DIRS: usize = 2000;

/// Folder names that hold generated output, installed dependencies, or caches.
const SKIPPED: [&str; 20] = [
    "node_modules",
    "target",
    "vendor",
    "venv",
    "env",
    "site-packages",
    "__pycache__",
    "bower_components",
    "dist",
    "build",
    "out",
    "obj",
    "coverage",
    "pods",
    "deriveddata",
    "bin",
    "tmp",
    "temp",
    "cache",
    "third_party",
];

/// A folder of a project and the lockfile names listed in it.
pub(super) struct LockDir {
    pub path: PathBuf,
    /// Path of this folder below the project folder, `""` or `"frontend/"`.
    pub prefix: String,
    /// Allow-listed names present, in allow-list order.
    pub names: Vec<&'static str>,
}

/// True for a folder name the walk does not enter.
pub(super) fn is_skipped(name: &str) -> bool {
    name.starts_with('.') || SKIPPED.contains(&name.to_ascii_lowercase().as_str())
}

/// The folders under `root` (and `root`) that list a lockfile. A folder in
/// `claimed` is another project in the same check: it is left for that
/// project to read, so no lockfile is read twice. The second value is a note
/// when the walk could not be completed.
pub(super) fn lock_dirs(root: &Path, claimed: &HashSet<PathBuf>) -> (Vec<LockDir>, Option<String>) {
    lock_dirs_within(root, claimed, MAX_DIRS)
}

/// [`lock_dirs`] listing at most `max_dirs` folders.
pub(super) fn lock_dirs_within(
    root: &Path,
    claimed: &HashSet<PathBuf>,
    max_dirs: usize,
) -> (Vec<LockDir>, Option<String>) {
    let mut found = Vec::new();
    let mut queue = VecDeque::from([(root.to_path_buf(), String::new(), 0_usize)]);
    let mut listed = 0;
    while let Some((path, prefix, depth)) = queue.pop_front() {
        if listed >= max_dirs {
            return (
                found,
                Some(format!(
                    "Looked in the first {max_dirs} folders of this project for lockfiles only."
                )),
            );
        }
        listed += 1;
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        let mut present: Vec<String> = Vec::new();
        let mut children: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if super::is_listed(&name) {
                present.push(name);
            } else if depth < MAX_DEPTH && enterable(&entry, &name) {
                children.push((name, entry.path()));
            }
        }
        children.sort();
        for (name, child) in children {
            if !claimed.contains(&child) {
                queue.push_back((child, format!("{prefix}{name}/"), depth + 1));
            }
        }
        let names: Vec<&'static str> = super::LOCKFILE_NAMES
            .iter()
            .copied()
            .filter(|listed| present.iter().any(|name| name == listed))
            .collect();
        if !names.is_empty() {
            found.push(LockDir {
                path,
                prefix,
                names,
            });
        }
    }
    (found, None)
}

/// A real folder (not a link or junction) that is not skipped by name and
/// whose listing is on this disk.
fn enterable(entry: &std::fs::DirEntry, name: &str) -> bool {
    if is_skipped(name) {
        return false;
    }
    let Ok(kind) = entry.file_type() else {
        return false;
    };
    if !kind.is_dir() || kind.is_symlink() {
        return false;
    }
    entry
        .metadata()
        .is_ok_and(|metadata| !is_placeholder(&metadata))
}
