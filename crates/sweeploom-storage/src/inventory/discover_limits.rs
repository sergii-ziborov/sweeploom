//! Budgets for project discovery.

use crate::parallel::walk_workers;

/// How far one discovery run may walk.
///
/// `projects_per_tree` counts git roots and outermost marker folders only; the
/// members of a project (crates, packages, apps) are found but never count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoverLimits {
    /// Deepest folder level entered below a tree root (the root is level 1).
    pub depth: usize,
    /// Folders read per tree.
    pub dirs_per_tree: usize,
    /// Git roots and outermost marker folders counted per tree.
    pub projects_per_tree: usize,
    /// Folders read across all trees of one run.
    pub dirs_total: usize,
    /// Worker threads; 1 walks the trees one after another.
    pub workers: usize,
}

impl DiscoverLimits {
    /// The budget of the Review scan and Cleanup > Project folders.
    #[must_use]
    pub fn review() -> Self {
        Self {
            depth: 10,
            dirs_per_tree: 10_000,
            projects_per_tree: 48,
            dirs_total: 250_000,
            workers: walk_workers(),
        }
    }

    /// A deep, quiet background pass for the project registry: it may cover a
    /// whole volume, so it uses two workers only.
    #[must_use]
    pub fn registry() -> Self {
        Self {
            depth: 14,
            dirs_per_tree: 300_000,
            projects_per_tree: 5_000,
            dirs_total: 3_000_000,
            workers: 2,
        }
    }
}

impl Default for DiscoverLimits {
    fn default() -> Self {
        Self::review()
    }
}
