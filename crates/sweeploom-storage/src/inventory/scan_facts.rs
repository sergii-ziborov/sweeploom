//! Project facts and subtree completeness gathered inside the Explorer walk.
//!
//! Both ride on what the walk already does: [`DirNotes`] looks at the names (and, for lockfiles,
//! the size and mtime) of the entries of one listing, and [`Cover`] folds one "had an error"
//! flag up the same completion chain that folds sizes. No extra syscall, no file is opened.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::facts::{LockFact, ProjectFacts, WalkedSubtree, is_lockfile_name};
use super::roots::is_discoverable_below;
use super::scan_fold::{Fold, is_inside_noise};
use super::scan_meta::FileMeta;
use crate::classify::is_project_marker_name;

/// Markers and lockfiles kept per folder; a folder with more is not a project folder anyone has.
const MAX_NAMES: usize = 16;
/// Clean children remembered per folder that turns out to hold an error.
const MAX_CLEAN_KIDS: usize = 8192;
/// Complete subtrees remembered while the walk runs.
const MAX_FRONTIER: usize = 50_000;
/// Complete subtrees the report keeps (the ones a project could be recorded in come first).
const MAX_REPORTED: usize = 2048;

/// What one directory listing showed about projects.
#[derive(Default)]
pub(super) struct DirNotes {
    markers: Vec<String>,
    locks: Vec<LockFact>,
}

impl DirNotes {
    /// A child folder: `.git`, `App.xcodeproj`.
    pub fn dir(&mut self, path: &Path) {
        if let Some(name) = name_of(path)
            && is_project_marker_name(name)
        {
            self.mark(name);
        }
    }

    /// A file: a manifest (`Cargo.toml`, `.git` in a worktree) or a lockfile.
    pub fn file(&mut self, path: &Path, meta: &FileMeta) {
        let Some(name) = name_of(path) else {
            return;
        };
        if is_project_marker_name(name) {
            self.mark(name);
        }
        if is_lockfile_name(name) && self.locks.len() < MAX_NAMES {
            self.locks.push(LockFact {
                name: name.to_owned(),
                size: meta.bytes,
                mtime: meta.mtime.map_or(0, secs),
            });
        }
    }

    fn mark(&mut self, name: &str) {
        if self.markers.len() < MAX_NAMES {
            self.markers.push(name.to_owned());
        }
    }

    fn into_facts(mut self, dir: &Path) -> ProjectFacts {
        self.markers.sort_unstable();
        self.markers.dedup();
        self.locks.sort_by(|left, right| left.name.cmp(&right.name));
        ProjectFacts {
            path: dir.to_path_buf(),
            markers: self.markers,
            locks: self.locks,
        }
    }
}

fn name_of(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

fn secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl Fold {
    /// `dir` was listed: remember it as a project folder when it holds a marker.
    pub fn project_dir(
        &mut self,
        dir: &Path,
        notes: DirNotes,
        scan_root: &Path,
        max_projects: usize,
    ) {
        if notes.markers.is_empty() {
            return;
        }
        // Registry checkouts, hidden tool homes and Library are not the user's projects.
        if is_inside_noise(dir) || !is_discoverable_below(scan_root, dir) {
            return;
        }
        if self.projects.len() >= max_projects {
            self.truncated = true;
            return;
        }
        if self.project_set.insert(dir.to_path_buf()) {
            self.projects.push(dir.to_path_buf());
            self.facts.push(notes.into_facts(dir));
        }
    }
}

/// One folder that is not finished yet.
#[derive(Default)]
struct Open {
    /// Children not finished.
    remaining: usize,
    /// This folder, or something below it, could not be read to the end.
    dirty: bool,
    /// Finished children with nothing wrong below them.
    clean: Vec<PathBuf>,
}

/// Which subtrees were read to the end. A folder is clean when it and everything below it was
/// listed without an error and the entry cap did not cut it. The report keeps the *outermost*
/// clean subtrees: the root alone when everything is clean, otherwise the clean siblings along
/// every chain that leads to an error.
#[derive(Default)]
pub(super) struct Cover {
    open: HashMap<PathBuf, Open>,
    frontier: Vec<PathBuf>,
}

impl Cover {
    /// `dir` was listed and has `children` folders still to read.
    pub fn opened(&mut self, dir: PathBuf, children: usize, dirty: bool) {
        let slot = Open {
            remaining: children,
            dirty,
            clean: Vec::new(),
        };
        self.open.insert(dir, slot);
    }

    /// `dir` and everything below it is read. `own_dirty` only counts for a folder that never
    /// had children. Returns the parent when `dir` was its last open child.
    pub fn closed(&mut self, dir: &Path, root: &Path, own_dirty: bool) -> Option<PathBuf> {
        let open = self.open.remove(dir).unwrap_or(Open {
            dirty: own_dirty,
            ..Open::default()
        });
        if dir == root {
            self.root_done(dir, open);
            return None;
        }
        let parent = dir.parent()?;
        let dirty = open.dirty;
        if dirty {
            // Its clean children are the outermost clean subtrees on this chain.
            self.add(open.clean);
        }
        let slot = self.open.get_mut(parent)?;
        slot.remaining = slot.remaining.saturating_sub(1);
        if dirty {
            slot.dirty = true;
        } else if slot.clean.len() < MAX_CLEAN_KIDS {
            slot.clean.push(dir.to_path_buf());
        }
        (slot.remaining == 0).then(|| parent.to_path_buf())
    }

    fn root_done(&mut self, root: &Path, open: Open) {
        if open.dirty {
            self.add(open.clean);
        } else {
            self.frontier = vec![root.to_path_buf()];
        }
    }

    fn add(&mut self, clean: Vec<PathBuf>) {
        let room = MAX_FRONTIER.saturating_sub(self.frontier.len());
        self.frontier.extend(clean.into_iter().take(room));
    }

    pub fn into_frontier(self) -> Vec<PathBuf> {
        self.frontier
    }
}

/// The subtrees of a finished walk: the root, and the complete subtrees inside it when the root
/// itself is not complete. Subtrees where no project is ever recorded are left out.
pub(super) fn subtrees(root: &Path, mut frontier: Vec<PathBuf>) -> Vec<WalkedSubtree> {
    let whole = frontier.len() == 1 && frontier[0] == root;
    let mut out = vec![WalkedSubtree {
        root: root.to_path_buf(),
        complete: whole,
    }];
    if !whole {
        frontier.retain(|path| is_discoverable_below(root, path));
        frontier.sort();
        frontier.truncate(MAX_REPORTED);
        out.extend(frontier.into_iter().map(|root| WalkedSubtree {
            root,
            complete: true,
        }));
    }
    out
}

#[cfg(test)]
#[path = "scan_facts_tests.rs"]
mod tests;
