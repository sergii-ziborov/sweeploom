//! Cargo target analyzer. Git safety comes from weavatrix-git, not a local Git.

use std::path::{Path, PathBuf};

use std::time::SystemTime;

use sweeploom_core::{Blocker, ProcessSnapshot, RebuildCost, Warning, authorize_generated};

use crate::cargo_manifest::{resolved_target_dir, workspace_root};
use crate::git::{GitSafety, inspect};
use crate::git_guard::{CARGO_TOOLS, Guard, ProjectGuard};
use crate::size::dir_extent;

/// How aggressively generated Cargo output can be trimmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CargoTrim {
    /// `target/incremental` only.
    Light,
    /// Incremental plus `target/debug`.
    Balanced,
    /// Whole `target` directory.
    Full,
}

/// One Cargo-generated cleanup offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CargoOffer {
    /// Project root.
    pub project: PathBuf,
    /// Path that would be deleted.
    pub path: PathBuf,
    /// Trim mode.
    pub mode: CargoTrim,
    /// Logical bytes under the path.
    pub logical_bytes: u64,
    /// False when sizing stopped early.
    pub size_complete: bool,
    /// Rebuild cost if deleted.
    pub rebuild: RebuildCost,
    /// True when auto-select is forbidden.
    pub blocked: bool,
    /// Why it is blocked, if it is.
    pub blocker: Option<Blocker>,
    /// Caution that does not block, such as uncommitted changes in the project.
    pub warning: Option<Warning>,
    /// Specific words for the blocker, such as `cargo.exe is using it`.
    pub detail: Option<String>,
    /// Newest write seen under the path.
    pub last_modified: Option<SystemTime>,
}

impl CargoOffer {
    fn apply_guard(&mut self, guard: Guard) {
        self.blocked = guard.blocker.is_some();
        self.blocker = guard.blocker;
        self.warning = guard.warning;
        self.detail = guard.detail;
        self.last_modified = self.last_modified.max(guard.newest);
    }
}

/// Discover Cargo generated-output offers for one project.
///
/// Workspace members share the root `target`. Offers are owned by that root
/// so Review/Projects do not size the same directory once per crate.
#[must_use]
pub fn cargo_offers(project: &Path, processes: &[ProcessSnapshot]) -> Vec<CargoOffer> {
    cargo_offers_with(project, processes, &inspect)
}

/// [`cargo_offers`] with a shared Git reader. Git is read only when a target exists.
pub(crate) fn cargo_offers_with(
    project: &Path,
    processes: &[ProcessSnapshot],
    git: &dyn Fn(&Path) -> GitSafety,
) -> Vec<CargoOffer> {
    if !project.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let owner = workspace_root(project);
    let mut offers = Vec::new();
    for target in cargo_target_dirs(&owner) {
        if !target.is_dir() {
            continue;
        }
        push_target_offers(&mut offers, &owner, &target);
    }
    if !offers.is_empty() {
        let guard = ProjectGuard::new(&owner, processes, &CARGO_TOOLS, git);
        let paths: Vec<&Path> = offers.iter().map(|offer| offer.path.as_path()).collect();
        let verdicts = guard.outputs(&paths);
        for (offer, verdict) in offers.iter_mut().zip(verdicts) {
            offer.apply_guard(verdict);
        }
    }
    offers
}

impl CargoTrim {
    /// Short UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "incremental",
            Self::Balanced => "debug",
            Self::Full => "full target",
        }
    }
}

fn cargo_target_dirs(project: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let hinted = resolved_target_dir(project);
    if let Ok(approved) = authorize_generated(project, &hinted, None) {
        dirs.push(approved.canonical_root);
    }
    let local = project.join("target");
    if !dirs.iter().any(|item| item == &local) && authorize_generated(project, &local, None).is_ok()
    {
        dirs.push(local);
    }
    dirs
}

fn push_target_offers(offers: &mut Vec<CargoOffer>, project: &Path, target: &Path) {
    for incremental in incremental_dirs(target) {
        push_offer(
            offers,
            project,
            &incremental,
            CargoTrim::Light,
            RebuildCost::Low,
        );
    }
    let debug = target.join("debug");
    push_offer(
        offers,
        project,
        &debug,
        CargoTrim::Balanced,
        RebuildCost::Medium,
    );
    push_offer(offers, project, target, CargoTrim::Full, RebuildCost::High);
}

fn push_offer(
    offers: &mut Vec<CargoOffer>,
    project: &Path,
    path: &Path,
    mode: CargoTrim,
    rebuild: RebuildCost,
) {
    if !path.exists() {
        return;
    }
    let extent = dir_extent(path);
    let size = extent.size;
    if size.bytes == 0 {
        return;
    }
    offers.push(CargoOffer {
        project: project.to_path_buf(),
        path: path.to_path_buf(),
        mode,
        logical_bytes: size.bytes,
        size_complete: size.complete,
        rebuild,
        blocked: false,
        blocker: None,
        warning: None,
        detail: None,
        last_modified: extent.newest,
    });
}

fn incremental_dirs(target: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        target.join("incremental"),
        target.join("debug").join("incremental"),
        target.join("release").join("incremental"),
    ];
    if let Ok(entries) = std::fs::read_dir(target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|item| item.to_str())
                .unwrap_or_default();
            if name.contains('-') {
                dirs.push(path.join("debug").join("incremental"));
                dirs.push(path.join("release").join("incremental"));
            }
        }
    }
    dirs.into_iter()
        .filter(|path| authorize_generated(target.parent().unwrap_or(target), path, None).is_ok())
        .collect()
}

#[cfg(test)]
#[path = "cargo_tests.rs"]
mod tests;
