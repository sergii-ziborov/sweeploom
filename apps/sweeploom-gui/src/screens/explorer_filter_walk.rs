use std::collections::HashSet;
use std::path::PathBuf;

use sweeploom_storage::{DirectoryNode, PathCategory, keep_nested_children};
use sweeploom_workstation::catalog::Policy;

use super::{Filter, Match, file_name, is_app_cache, is_archive_file};

pub(super) struct Walk {
    pub(super) projects: HashSet<PathBuf>,
    /// Folders a catalog rule already claimed.
    pub(super) covered: HashSet<PathBuf>,
    /// Folders that hold a claimed one.
    pub(super) holders: HashSet<PathBuf>,
    pub(super) home: PathBuf,
    pub(super) root: PathBuf,
    pub(super) out: Vec<(Filter, Match)>,
    /// Projects of the report the walk met in the tree.
    pub(super) seen_projects: HashSet<PathBuf>,
    /// Filters whose matches may be missing some: a folder with rows the tree dropped.
    pub(super) open: HashSet<Filter>,
}

/// Rows the scan keeps for one folder, and how deep it keeps folders below the root.
const MAX_DEPTH: usize = 8;

impl Walk {
    /// The tree dropped some of this folder's sub-folders: the ones past the 64 largest, or all
    /// of them below the walk's depth limit. What they hold is in the folder's own size only.
    fn lost_children(&self, node: &DirectoryNode) -> bool {
        if node.is_file || !keep_nested_children(&node.path) {
            return false;
        }
        let kept = node.children.iter().filter(|child| !child.is_file).count() as u64;
        let too_deep = node
            .path
            .strip_prefix(&self.root)
            .is_ok_and(|rel| rel.components().count() > MAX_DEPTH);
        kept < node.directories || (too_deep && node.directories > 0)
    }

    fn push(&mut self, filter: Filter, node: &DirectoryNode, label: Option<&'static str>) {
        if node.incomplete {
            self.open.insert(filter);
        }
        self.out.push((
            filter,
            Match {
                path: node.path.clone(),
                bytes: node.disk_bytes(),
                label,
                // Cache folders found by name or category are caches for Clean generated.
                policy: (filter == Filter::Caches).then_some(Policy::Cache),
            },
        ));
    }

    pub(super) fn visit(&mut self, node: &DirectoryNode, in_project: bool, in_umbrella: bool) {
        let is_project = self.projects.contains(&node.path);
        if is_project {
            self.seen_projects.insert(node.path.clone());
            self.push(Filter::Projects, node, None);
        }
        if self.lost_children(node) {
            if in_project || is_project {
                self.open.insert(Filter::BuildOutput);
            } else {
                self.open.extend([
                    Filter::BuildOutput,
                    Filter::Projects,
                    Filter::Caches,
                    Filter::Archives,
                ]);
            }
        }
        let claimed = self.covered.contains(&node.path);
        if in_project
            && matches!(
                node.category,
                PathCategory::Generated | PathCategory::Dependencies
            )
        {
            self.push(Filter::BuildOutput, node, None);
            return;
        }
        if !in_project && !claimed {
            // `~/.cache` holds one folder per tool: the ones no rule claimed are caches too.
            let cache = in_umbrella || is_app_cache(node);
            if cache && !self.holders.contains(&node.path) {
                self.push(Filter::Caches, node, None);
                return;
            }
            if is_archive_file(node) || self.is_download_or_trash(node) {
                self.push(Filter::Archives, node, None);
            }
        }
        if claimed {
            return;
        }
        let umbrella = !in_project && is_app_cache(node) && self.holders.contains(&node.path);
        for child in &node.children {
            self.visit(child, in_project || is_project, umbrella);
        }
    }

    fn is_download_or_trash(&self, node: &DirectoryNode) -> bool {
        let path = node.path.as_path();
        path == self.home.join("Downloads")
            || path == self.home.join(".Trash")
            || (file_name(path).eq_ignore_ascii_case("$Recycle.Bin")
                && path.parent().is_some_and(|up| up.parent().is_none()))
    }
}
