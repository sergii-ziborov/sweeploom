//! Find project markers without walking generated trees.
//!
//! Every top-level folder of a root is walked on its own worker with its own
//! folder and project budget, so one huge tree cannot starve its siblings. A
//! folder of repos is split into its children first, so it does not share one
//! budget either. One `read_dir` per folder; names and `d_type` decide.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::discover_limits::DiscoverLimits;
use super::discover_scan::{scan_dir, split_repo_folder};
use super::discover_volume::expand_volume_children;
use super::roots::is_discoverable_below;
use super::roots_system::is_volume_root;
use crate::parallel::parallel_map;

/// A unit of discovery work.
enum Task {
    /// A root that is itself a project.
    Project(PathBuf),
    /// A folder walked on its own budget. `inside` is true below a project, so
    /// the markers found there are members and do not count toward the cap.
    Tree { path: PathBuf, inside: bool },
}

struct Ctx<'a> {
    limits: &'a DiscoverLimits,
    total: AtomicUsize,
    stop: &'a AtomicBool,
    on_found: &'a (dyn Fn(&Path) + Sync),
}

/// Discover project roots under `root`, skipping `target` / `node_modules` / AppData.
#[must_use]
pub fn discover_projects(root: &Path, max_projects: usize) -> Vec<PathBuf> {
    discover_projects_from(&[root.to_path_buf()], max_projects)
}

/// Discover across several roots in parallel with the Review budget.
#[must_use]
pub fn discover_projects_from(roots: &[PathBuf], max_projects: usize) -> Vec<PathBuf> {
    discover_projects_with(
        roots,
        max_projects,
        &DiscoverLimits::review(),
        &AtomicBool::new(false),
        &|_| {},
    )
}

/// Discover across several roots in parallel. Roots covered by another root
/// and duplicate projects are dropped; order follows `roots`, then names.
///
/// `on_found` is called from worker threads as each project turns up, so a
/// caller can stream results. Setting `stop` ends the walk early; what was
/// found so far is still returned.
#[must_use]
pub fn discover_projects_with(
    roots: &[PathBuf],
    max_projects: usize,
    limits: &DiscoverLimits,
    stop: &AtomicBool,
    on_found: &(dyn Fn(&Path) + Sync),
) -> Vec<PathBuf> {
    let ctx = Ctx {
        limits,
        total: AtomicUsize::new(limits.dirs_total),
        stop,
        on_found,
    };
    let workers = limits.workers.max(1);
    let seeds = seed_tasks(roots, limits.depth);
    let tasks: Vec<Task> = parallel_map(seeds, workers, |task| split_task(task, stop))
        .into_iter()
        .flatten()
        .collect();
    let found = parallel_map(tasks, workers, |task| match task {
        Task::Project(path) => {
            on_found(&path);
            vec![path]
        }
        Task::Tree { path, inside } => walk_tree(path, inside, &ctx),
    });
    let mut seen = HashSet::new();
    let found: Vec<Vec<PathBuf>> = found
        .into_iter()
        .map(|tree| {
            tree.into_iter()
                .filter(|path| seen.insert(path.clone()))
                .collect()
        })
        .collect();
    fair_take(found, max_projects)
}

/// One task per project root and per top-level folder of every root.
fn seed_tasks(roots: &[PathBuf], depth: usize) -> Vec<Task> {
    let mut tasks = Vec::new();
    for root in distinct_roots(roots, depth) {
        let Some(scan) = scan_dir(&root) else {
            continue;
        };
        let inside = scan.marker;
        let volume = is_volume_root(&root);
        if inside {
            tasks.push(Task::Project(root));
        }
        let children = if volume {
            expand_volume_children(scan.children)
        } else {
            scan.children
        };
        tasks.extend(children.into_iter().map(|path| Task::Tree { path, inside }));
    }
    tasks
}

/// Replace a tree that only holds repos by one tree per child.
fn split_task(task: Task, stop: &AtomicBool) -> Vec<Task> {
    match task {
        Task::Tree { path, inside } if !stop.load(Ordering::Relaxed) => split_repo_folder(&path)
            .into_iter()
            .map(|path| Task::Tree { path, inside })
            .collect(),
        other => vec![other],
    }
}

/// Keep at most `max` projects, taking them round-robin across trees so a
/// monorepo early in the list cannot crowd out the repositories after it.
/// Within a tree, outer projects come first and survive.
fn fair_take(found: Vec<Vec<PathBuf>>, max: usize) -> Vec<PathBuf> {
    let mut quota = vec![0_usize; found.len()];
    let mut taken = 0;
    for round in 0.. {
        let before = taken;
        for (tree, slot) in found.iter().zip(quota.iter_mut()) {
            if taken < max && tree.len() > round {
                *slot += 1;
                taken += 1;
            }
        }
        if taken == before {
            break;
        }
    }
    found
        .into_iter()
        .zip(quota)
        .flat_map(|(tree, quota)| tree.into_iter().take(quota))
        .collect()
}

fn distinct_roots(roots: &[PathBuf], depth: usize) -> Vec<PathBuf> {
    let mut unique: Vec<PathBuf> = Vec::new();
    for root in roots {
        // Same shape as inventory paths: no `\\?\` verbatim prefix on Windows.
        let root = crate::canonical_path(root);
        if root.is_dir() && !unique.contains(&root) {
            unique.push(root);
        }
    }
    unique
        .iter()
        .filter(|root| !unique.iter().any(|other| covers(other, root, depth)))
        .cloned()
        .collect()
}

fn covers(outer: &Path, inner: &Path, depth: usize) -> bool {
    outer != inner
        && inner
            .strip_prefix(outer)
            .is_ok_and(|rel| rel.components().count() < depth)
        && is_discoverable_below(outer, inner)
}

fn walk_tree(start: PathBuf, inside: bool, ctx: &Ctx) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut counted = 0_usize;
    let mut dirs = 0_usize;
    let mut stack = vec![(start, 1_usize, inside)];
    while let Some((dir, depth, inside)) = stack.pop() {
        if dirs >= ctx.limits.dirs_per_tree
            || counted >= ctx.limits.projects_per_tree
            || ctx.stop.load(Ordering::Relaxed)
            || !take(&ctx.total)
        {
            break;
        }
        dirs += 1;
        let Some(scan) = scan_dir(&dir) else {
            continue;
        };
        let inside_here = inside || scan.marker;
        if depth < ctx.limits.depth {
            stack.extend(
                scan.children
                    .into_iter()
                    .rev()
                    .map(|child| (child, depth + 1, inside_here)),
            );
        }
        if scan.marker {
            // Members of a project never count; a nested git root still does.
            counted += usize::from(!inside || scan.git);
            (ctx.on_found)(&dir);
            found.push(dir);
        }
    }
    found
}

fn take(total: &AtomicUsize) -> bool {
    let mut left = total.load(Ordering::Relaxed);
    while left > 0 {
        match total.compare_exchange_weak(left, left - 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(actual) => left = actual,
        }
    }
    false
}
