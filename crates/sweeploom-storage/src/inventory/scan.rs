//! Parallel walk and bottom-up aggregation.
//!
//! Folders are read on a bounded worker pool from a shared stack; each folder
//! folds into its parent once its last child is done. Names, types and (on
//! Windows) file sizes come from the directory listing; on Unix each file costs
//! one `lstat`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use weavatrix_scan::WalkError;

use super::facts::WalkedSubtree;
use super::node::{DirectoryNode, InventoryLimits, InventoryReport};
use super::scan_fold::Fold;
use super::scan_queue::Queue;
use super::scan_shared::Shared;
use crate::parallel::walk_workers;

const TICK: Duration = Duration::from_millis(150);

/// Live walk counters for the Explorer UI.
#[derive(Clone, Debug, Default)]
pub struct ScanTick {
    /// Entries visited so far.
    pub entries: u64,
    /// Logical bytes rolled up to the scan root, if known.
    pub logical_bytes: u64,
    /// Allocated bytes so far, when available.
    pub allocated_bytes: Option<u64>,
    /// Path currently being absorbed.
    pub hint: String,
    /// Snapshot of the root node so the table can stream folders.
    pub root: Option<DirectoryNode>,
}

/// Scan `root` into a folder-inspector tree.
pub fn scan_inventory(root: &Path, limits: InventoryLimits) -> Result<InventoryReport, WalkError> {
    scan_inventory_with(root, limits, |_| {})
}

/// Scan and report progress. `on_tick` runs on the calling thread while
/// subtree workers walk in parallel.
pub fn scan_inventory_with(
    root: &Path,
    limits: InventoryLimits,
    on_tick: impl FnMut(ScanTick),
) -> Result<InventoryReport, WalkError> {
    scan_inventory_cancellable(root, limits, &AtomicBool::new(false), on_tick)
}

/// Like [`scan_inventory_with`], and stops early once `stop` is set. The walk then ends within
/// a tick or two and the report is capped, so callers that stopped it drop it.
pub fn scan_inventory_cancellable(
    root: &Path,
    limits: InventoryLimits,
    stop: &AtomicBool,
    on_tick: impl FnMut(ScanTick),
) -> Result<InventoryReport, WalkError> {
    walk(root, limits, stop, true, on_tick)
}

/// Like [`scan_inventory_cancellable`], for a caller that only shows counters: its ticks carry
/// no `root` preview, and none is built, so the walkers are not held up for it.
pub fn scan_inventory_counting(
    root: &Path,
    limits: InventoryLimits,
    stop: &AtomicBool,
    on_tick: impl FnMut(ScanTick),
) -> Result<InventoryReport, WalkError> {
    walk(root, limits, stop, false, on_tick)
}

fn walk(
    root: &Path,
    limits: InventoryLimits,
    stop: &AtomicBool,
    preview: bool,
    mut on_tick: impl FnMut(ScanTick),
) -> Result<InventoryReport, WalkError> {
    let scan_root = crate::canonical_path(root);
    let shared = Shared::new(limits);
    let queue = Queue::new(&scan_root, &shared);
    if stop.load(Ordering::Relaxed) {
        shared.stop();
    }
    std::thread::scope(|scope| {
        for _ in 0..walk_workers() {
            scope.spawn(|| queue.work());
        }
        let mut last_tick = Instant::now();
        while !queue.is_done() {
            std::thread::sleep(Duration::from_millis(20));
            if stop.load(Ordering::Relaxed) {
                shared.stop();
            }
            if last_tick.elapsed() >= TICK {
                last_tick = Instant::now();
                let (root, logical_bytes, allocated_bytes) = if preview {
                    let root = queue.preview();
                    let (logical, allocated) = (root.logical_bytes, root.allocated_bytes);
                    (Some(root), logical, allocated)
                } else {
                    let (logical, allocated) = queue.totals();
                    (None, logical, allocated)
                };
                on_tick(ScanTick {
                    entries: shared.entries(),
                    logical_bytes,
                    allocated_bytes,
                    hint: shared.hint(),
                    root,
                });
            }
        }
    });
    let (fold, walked) = queue.into_parts();
    Ok(finish(fold, walked, &scan_root, &shared))
}

fn finish(
    mut fold: Fold,
    walked: Vec<WalkedSubtree>,
    scan_root: &Path,
    shared: &Shared,
) -> InventoryReport {
    let capped = shared.capped();
    let mut tree = fold.take(scan_root);
    tree.incomplete |= capped;
    tree.logical_bytes = tree.logical_bytes.max(fold.visited_logical);
    if fold.is_project(scan_root) {
        fold.project_bytes
            .insert(scan_root.to_path_buf(), tree.logical_bytes);
        fold.project_disk_bytes
            .insert(scan_root.to_path_buf(), tree.disk_bytes());
    }
    // Workers finish in any order; keep a stable, path-ordered project list.
    let mut projects = fold.projects;
    projects.sort();
    let projects_truncated = fold.truncated || projects.len() > shared.limits.max_projects;
    projects.truncate(shared.limits.max_projects);
    let kept: std::collections::HashSet<&Path> =
        projects.iter().map(|path| path.as_path()).collect();
    fold.project_bytes
        .retain(|path, _| kept.contains(path.as_path()));
    fold.project_disk_bytes
        .retain(|path, _| kept.contains(path.as_path()));
    let mut project_facts = fold.facts;
    project_facts.retain(|facts| kept.contains(facts.path.as_path()));
    project_facts.sort_by(|left, right| left.path.cmp(&right.path));
    let git_roots = git_roots(&project_facts);
    InventoryReport {
        root: scan_root.to_path_buf(),
        tree,
        projects,
        project_bytes: fold.project_bytes.into_iter().collect(),
        project_disk_bytes: fold.project_disk_bytes.into_iter().collect(),
        entries: shared.entries(),
        errors: fold.errors,
        capped,
        project_facts,
        projects_truncated,
        walked,
        git_roots,
        unread: shared.take_unread(),
    }
}

/// Project folders whose listing held a `.git` entry.
fn git_roots(facts: &[super::facts::ProjectFacts]) -> Vec<PathBuf> {
    facts
        .iter()
        .filter(|item| item.markers.iter().any(|marker| marker == ".git"))
        .map(|item| item.path.clone())
        .collect()
}
