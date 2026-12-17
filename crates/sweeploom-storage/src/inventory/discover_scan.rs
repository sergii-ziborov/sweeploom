//! One folder read for discovery, and the "folder of repos" split.

use std::fs;
use std::path::{Path, PathBuf};

use super::roots::is_skip_name;
use super::roots_system::skips_child;
use crate::classify::is_project_marker_name;

/// Folder reads one split decision may spend on probing, so a huge folder with
/// no repos in it costs a bounded amount.
const PROBE_BUDGET: usize = 2048;
/// How many folder levels of "folder of folders of repos" are split.
const SPLIT_LEVELS: usize = 2;

/// What one `read_dir` of a folder tells discovery.
pub(super) struct Scan {
    /// The folder holds a project marker (`Cargo.toml`, `.git`, ...).
    pub marker: bool,
    /// The folder is a git root (`.git` as folder or file).
    pub git: bool,
    /// Child folders worth entering, sorted by name.
    pub children: Vec<PathBuf>,
}

/// Marker presence plus child folders worth entering, sorted by name.
///
/// One `read_dir`; names and `d_type` decide, no per-entry `stat`.
pub(super) fn scan_dir(dir: &Path) -> Option<Scan> {
    let entries = fs::read_dir(dir).ok()?;
    let mut scan = Scan {
        marker: false,
        git: false,
        children: Vec::new(),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        scan.marker |= is_project_marker_name(name);
        scan.git |= name == ".git";
        // `file_type` comes from `d_type`; symlinked folders are not followed.
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && !is_skip_name(name)
            && !skips_child(dir, name)
        {
            scan.children.push(entry.path());
        }
    }
    scan.children.sort();
    Some(scan)
}

/// True for a folder with no marker of its own that holds a project in a child
/// folder, or in a grandchild: a "folder of repos" such as
/// `~/Documents/GitHub/MyProjects`.
pub(super) fn is_repo_folder(dir: &Path) -> bool {
    let mut budget = PROBE_BUDGET;
    scan_dir(dir).is_some_and(|scan| holds_projects(&scan, SPLIT_LEVELS, &mut budget))
}

fn holds_projects(scan: &Scan, levels: usize, budget: &mut usize) -> bool {
    !scan.marker
        && scan.children.iter().any(|child| {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            scan_dir(child).is_some_and(|inner| {
                inner.marker || (levels > 1 && holds_projects(&inner, levels - 1, budget))
            })
        })
}

/// Split a folder of repos into its children, each a tree of its own, so one
/// folder with dozens of repos does not share a single project budget.
/// Any other folder is returned unchanged.
pub(super) fn split_repo_folder(dir: &Path) -> Vec<PathBuf> {
    let mut budget = PROBE_BUDGET;
    split(dir, SPLIT_LEVELS, &mut budget)
}

fn split(dir: &Path, levels: usize, budget: &mut usize) -> Vec<PathBuf> {
    match scan_dir(dir) {
        Some(scan) if levels > 0 && holds_projects(&scan, levels, budget) => scan
            .children
            .iter()
            .flat_map(|child| split(child, levels - 1, budget))
            .collect(),
        _ => vec![dir.to_path_buf()],
    }
}
