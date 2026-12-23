//! The flat list a filter chip shows: its matches in the order of the sort, each one open to
//! its own subtree with the same recursion as the tree.

use std::collections::HashSet;
use std::path::Path;

use sweeploom_storage::InventoryReport;

use super::explorer_filter::Match;
use super::explorer_rows::{Keys, Line, Lines, ROW_CAP, collect, line_of, sorted};
use crate::sort::Sort;

/// One row per match, with the folder it sits in shown after the name.
pub(super) fn filtered_lines(
    report: &InventoryReport,
    matches: &[Match],
    sort: Sort,
    expanded: &HashSet<String>,
    keys: Keys<'_>,
) -> Lines {
    let nodes: Vec<_> = matches
        .iter()
        .filter_map(|item| report.node(&item.path))
        .collect();
    let mut out = Lines {
        rows: Vec::new(),
        truncated: false,
    };
    for node in sorted(nodes, sort, keys) {
        if out.rows.len() >= ROW_CAP {
            out.truncated = true;
            break;
        }
        let mut line: Line = line_of(node, 0, expanded);
        line.parent = parent_text(&node.path, &report.root);
        let open = line.expanded;
        out.rows.push(line);
        if open {
            collect(node, 1, (sort, keys), expanded, &mut out);
        }
    }
    out
}

/// The folder above `path`, relative to the scan root when it is inside it.
fn parent_text(path: &Path, root: &Path) -> String {
    let Some(parent) = path.parent() else {
        return String::new();
    };
    match parent.strip_prefix(root) {
        Ok(rest) if rest.as_os_str().is_empty() => crate::format::short_path(root),
        Ok(rest) => rest.display().to_string(),
        Err(_) => crate::format::short_path(parent),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use sweeploom_storage::{DirectoryNode, PathCategory};

    use super::*;

    fn node(path: &str, bytes: u64, children: Vec<DirectoryNode>) -> DirectoryNode {
        DirectoryNode {
            path: PathBuf::from(path),
            logical_bytes: bytes,
            allocated_bytes: None,
            files: 1,
            directories: children.len() as u64,
            newest_mtime: None,
            newest_source_mtime: None,
            newest_generated_mtime: None,
            category: PathCategory::Generated,
            children,
            is_file: false,
            incomplete: false,
        }
    }

    fn matched(path: &str, bytes: u64) -> Match {
        Match {
            path: PathBuf::from(path),
            bytes,
            label: None,
            policy: None,
        }
    }

    #[test]
    fn matches_are_sorted_named_with_their_parent_and_open_to_their_subtree() {
        let report = InventoryReport {
            root: PathBuf::from("/r"),
            tree: node(
                "/r",
                60,
                vec![
                    node(
                        "/r/a",
                        20,
                        vec![node(
                            "/r/a/target",
                            20,
                            vec![node("/r/a/target/debug", 15, vec![])],
                        )],
                    ),
                    node("/r/b", 40, vec![node("/r/b/target", 40, vec![])]),
                ],
            ),
            projects: Vec::new(),
            project_bytes: Vec::new(),
            project_disk_bytes: Vec::new(),
            entries: 0,
            errors: 0,
            capped: false,
            project_facts: Vec::new(),
            projects_truncated: false,
            walked: Vec::new(),
            git_roots: Vec::new(),
            unread: Vec::new(),
        };
        let matches = [matched("/r/a/target", 20), matched("/r/b/target", 40)];
        let mut open = HashSet::new();
        let lines = filtered_lines(&report, &matches, Sort::size_desc(), &open, Keys::none());
        let names: Vec<(&str, &str)> = lines
            .rows
            .iter()
            .map(|line| (line.name.as_str(), line.parent.as_str()))
            .collect();
        assert_eq!(names, [("target", "b"), ("target", "a")]);
        assert!(!lines.truncated);
        open.insert(super::super::explorer_rows::path_key(Path::new(
            "/r/a/target",
        )));
        let lines = filtered_lines(&report, &matches, Sort::size_desc(), &open, Keys::none());
        assert_eq!(lines.rows.len(), 3);
        assert_eq!(lines.rows[2].name, "debug");
        assert_eq!(lines.rows[2].depth, 1);
    }
}
