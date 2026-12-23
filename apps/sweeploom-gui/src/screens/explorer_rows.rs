//! Explorer tree rows. Collapse does not walk the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, PathCategory};

use crate::sort::{Col, Sort};

/// Most rows one table shows.
pub(super) const ROW_CAP: usize = 256;

/// One visible folder row after expand/collapse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Nesting level under the scan root.
    pub depth: usize,
    /// Full path. Used as the collapse key.
    pub path: PathBuf,
    /// File name.
    pub name: String,
    /// Where the folder is, for a filtered list where the name alone is ambiguous.
    pub parent: String,
    /// Logical bytes.
    pub bytes: u64,
    /// Logical size, for sparse-file details.
    pub logical_bytes: u64,
    /// File instead of folder.
    pub is_file: bool,
    /// Files under this node.
    pub files: u64,
    /// Folder category.
    pub category: PathCategory,
    /// True when this node has child folders in the inspector tree.
    pub has_children: bool,
    /// True when those children are currently shown.
    pub expanded: bool,
}

/// The rows, and whether more than [`ROW_CAP`] existed.
pub(crate) struct Lines {
    pub rows: Vec<Line>,
    pub truncated: bool,
}

/// Change of a folder's size between its last two comparable scans, 0 when unknown.
pub(super) type Delta<'a> = &'a dyn Fn(&Path) -> i128;

/// What the Change and Kind sorts compare. Both read what the cells show.
#[derive(Clone, Copy)]
pub(super) struct Keys<'a> {
    pub delta: Delta<'a>,
    /// The Kind column's text of a folder.
    pub kind: &'a dyn Fn(&DirectoryNode) -> String,
}

impl Keys<'static> {
    /// No history and no kinds: only Name, Size and Files sort.
    #[cfg(test)]
    pub(super) fn none() -> Self {
        Self {
            delta: &|_| 0,
            kind: &|_| String::new(),
        }
    }
}

/// Flatten the inspector tree. Only expanded folders reveal children.
#[cfg(test)]
#[must_use]
pub fn visible_lines(root: &DirectoryNode, sort: Sort, expanded: &HashSet<String>) -> Vec<Line> {
    tree_lines(root, sort, expanded, Keys::none()).rows
}

/// The tree's rows, ordered by `delta` when the sort is by Change.
pub(super) fn tree_lines(
    root: &DirectoryNode,
    sort: Sort,
    expanded: &HashSet<String>,
    keys: Keys<'_>,
) -> Lines {
    let mut out = Lines {
        rows: Vec::new(),
        truncated: false,
    };
    collect(root, 0, (sort, keys), expanded, &mut out);
    out
}

pub(crate) fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `nodes` in the order of `sort`.
pub(super) fn sorted<'a>(
    mut nodes: Vec<&'a DirectoryNode>,
    sort: Sort,
    keys: Keys<'_>,
) -> Vec<&'a DirectoryNode> {
    let name = |node: &DirectoryNode| {
        node.path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    let by_kind = sort.col == Col::Status;
    // The Kind text is worked out once per row, and only when the sort asks for it. Rows with
    // no kind go last, and equal kinds keep their size order.
    let kinds: std::collections::HashMap<&Path, String> = if by_kind {
        nodes
            .iter()
            .map(|node| (node.path.as_path(), (keys.kind)(node).to_lowercase()))
            .collect()
    } else {
        std::collections::HashMap::new()
    };
    let kind = |node: &DirectoryNode| kinds.get(node.path.as_path()).cloned().unwrap_or_default();
    nodes.sort_by(|left, right| match sort.col {
        Col::Name => name(left).cmp(&name(right)),
        Col::Status => {
            let (a, b) = (kind(left), kind(right));
            a.is_empty()
                .cmp(&b.is_empty())
                .then(a.cmp(&b))
                .then(right.disk_bytes().cmp(&left.disk_bytes()))
        }
        Col::Procs => left.files.cmp(&right.files),
        Col::Change => (keys.delta)(&left.path).cmp(&(keys.delta)(&right.path)),
        _ => left.disk_bytes().cmp(&right.disk_bytes()),
    });
    if sort.desc {
        nodes.reverse();
    }
    nodes
}

/// The row of `node`, open when it has children and its key is in `expanded`.
pub(super) fn line_of(node: &DirectoryNode, depth: usize, expanded: &HashSet<String>) -> Line {
    let has_children = !node.children.is_empty();
    Line {
        depth,
        path: node.path.clone(),
        name: row_name(&node.path),
        parent: String::new(),
        bytes: node.disk_bytes(),
        logical_bytes: node.logical_bytes,
        is_file: node.is_file,
        files: node.files,
        category: node.category,
        has_children,
        expanded: has_children && expanded.contains(&path_key(&node.path)),
    }
}

/// Add `node`'s children (and the open ones below them) as rows.
pub(super) fn collect(
    node: &DirectoryNode,
    depth: usize,
    order: (Sort, Keys<'_>),
    expanded: &HashSet<String>,
    out: &mut Lines,
) {
    if depth > 12 {
        return;
    }
    let children = sorted(node.children.iter().collect(), order.0, order.1);
    for child in children {
        if out.rows.len() >= ROW_CAP {
            out.truncated = true;
            return;
        }
        let line = line_of(child, depth, expanded);
        let open = line.expanded;
        out.rows.push(line);
        if open {
            collect(child, depth + 1, order, expanded, out);
        }
    }
}

fn row_name(path: &Path) -> String {
    super::simulator::folder_label(path).unwrap_or_else(|| {
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(".")
            .to_owned()
    })
}

#[cfg(test)]
#[path = "explorer_rows_tests.rs"]
mod tests;
