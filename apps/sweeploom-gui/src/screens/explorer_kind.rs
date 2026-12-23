//! The Kind column: what the saved scan knows about a folder, without reading the disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, PathCategory};

use super::{Filter, is_app_cache, is_archive_file};

/// What the Kind column needs besides the node.
pub(crate) struct KindCtx<'a> {
    pub projects: &'a [PathBuf],
    pub git: &'a [PathBuf],
    pub named: &'a HashMap<PathBuf, (Filter, &'static str)>,
}

/// The text of the Kind column. Empty when nothing is known: no "Unknown".
pub(crate) fn kind_label(node: &DirectoryNode, ctx: &KindCtx) -> String {
    let has = |list: &[PathBuf], path: &Path| {
        list.binary_search_by(|item| item.as_path().cmp(path))
            .is_ok()
    };
    if has(ctx.projects, &node.path) {
        return if has(ctx.git, &node.path) {
            "Project · Git"
        } else {
            "Project"
        }
        .to_owned();
    }
    if let Some((filter, label)) = ctx.named.get(&node.path) {
        let head = match filter {
            Filter::Packages => "Package cache",
            Filter::AiModels => "AI models",
            Filter::Archives => "Archive",
            Filter::Caches => return "Cache".to_owned(),
            _ => return (*label).to_owned(),
        };
        return format!("{head} · {label}");
    }
    let in_project = node
        .path
        .ancestors()
        .skip(1)
        .any(|up| has(ctx.projects, up));
    match node.category {
        PathCategory::Generated if in_project => return "Build output".to_owned(),
        PathCategory::Dependencies if in_project => return "Dependencies".to_owned(),
        _ => {}
    }
    if is_archive_file(node) {
        return "Archive".to_owned();
    }
    if is_app_cache(node) {
        return "Cache".to_owned();
    }
    if node.category == PathCategory::UserData {
        return "User data".to_owned();
    }
    match inside(ctx.projects, &node.path) {
        0 => String::new(),
        1 => "Contains 1 project".to_owned(),
        count => format!("Contains {count} projects"),
    }
}

/// How many of the sorted `projects` sit below `path`.
fn inside(projects: &[PathBuf], path: &Path) -> usize {
    let low = projects.partition_point(|item| item.as_path() < path);
    let high = projects.partition_point(|item| item.as_path() < path || item.starts_with(path));
    let own = usize::from(projects.get(low).is_some_and(|item| item == path));
    high - low - own
}
