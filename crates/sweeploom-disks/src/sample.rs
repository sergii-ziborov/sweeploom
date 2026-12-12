//! Picks the files to place on the cluster map. Owner: D1.
//!
//! Each root of a [`SampleInput`] is a file (taken as is) or a folder (walked breadth first,
//! symbolic links and junctions skipped, at most 2,000 directory entries, the 40 largest files
//! kept). All roots together give at most 400 files. A budget closure ends the walk early.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::model_more::{SampleInput, SpaceClass};

#[cfg(test)]
#[path = "sample_tests.rs"]
mod tests;

/// Files placed in all.
pub const MAX_FILES: usize = 400;
/// Files kept per folder root, largest first.
pub const PER_FOLDER: usize = 40;
/// Directory entries read per folder root.
pub const MAX_ENTRIES: usize = 2000;

/// Files to place for `input`, with their class and size. `stop` is polled while walking.
#[must_use]
pub fn collect(input: &SampleInput, stop: &AtomicBool) -> Vec<(PathBuf, SpaceClass, u64)> {
    collect_with(input, stop, &mut || false)
}

/// Like [`collect`], and also stops when `expired()` is true (the caller's time budget).
#[must_use]
pub fn collect_with(
    input: &SampleInput,
    stop: &AtomicBool,
    expired: &mut dyn FnMut() -> bool,
) -> Vec<(PathBuf, SpaceClass, u64)> {
    let mut out: Vec<(PathBuf, SpaceClass, u64)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut done = |stop: &AtomicBool| stop.load(Ordering::Relaxed) || expired();
    for (root, class, bytes) in &input.roots {
        if out.len() >= MAX_FILES || done(stop) {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(root) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            if seen.insert(root.clone()) {
                out.push((
                    root.clone(),
                    *class,
                    if *bytes > 0 { *bytes } else { meta.len() },
                ));
            }
        } else if meta.is_dir() {
            for (path, size) in largest_in(root, stop, &mut done) {
                if out.len() >= MAX_FILES {
                    break;
                }
                if seen.insert(path.clone()) {
                    out.push((path, *class, size));
                }
            }
        }
    }
    out.truncate(MAX_FILES);
    out
}

/// The largest files under `root`, found by a breadth-first walk of at most
/// [`MAX_ENTRIES`] directory entries.
fn largest_in(
    root: &Path,
    stop: &AtomicBool,
    done: &mut dyn FnMut(&AtomicBool) -> bool,
) -> Vec<(PathBuf, u64)> {
    let mut files: Vec<(PathBuf, u64)> = Vec::new();
    let mut queue = VecDeque::from([root.to_path_buf()]);
    let mut entries = 0_usize;
    'walk: while let Some(dir) = queue.pop_front() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            entries += 1;
            if entries > MAX_ENTRIES || (entries.is_multiple_of(64) && done(stop)) {
                break 'walk;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                queue.push_back(entry.path());
            } else if kind.is_file() {
                let size = entry.metadata().map_or(0, |meta| meta.len());
                if size > 0 {
                    files.push((entry.path(), size));
                }
            }
        }
    }
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    files.truncate(PER_FOLDER);
    files
}
