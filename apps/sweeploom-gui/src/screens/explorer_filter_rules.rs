//! The catalog rules behind the Packages, AI models, Archives, Docker and Xcode filters.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, InventoryReport};
use sweeploom_workstation::catalog::{Policy, Section, for_host};

use super::{Filter, FilterIndex, Match};
use crate::native_cleanup::Pane;

/// `max_children_per_dir` of the GUI walk: a folder with this many rows may have dropped some.
const CHILD_CAP: usize = 64;

/// Where a catalog path is in a scan tree.
pub(super) enum Resolved<'a> {
    /// The tree has that folder.
    Found(&'a DirectoryNode),
    /// A folder above it is in the tree but was kept as one row, or lost its small rows.
    Hidden(&'a DirectoryNode),
    /// Not in the tree: not scanned, or not there.
    Missing,
}

/// Walk down `report.tree` towards `path`. No guessing: a flattened folder is `Hidden`.
pub(super) fn resolve<'a>(report: &'a InventoryReport, path: &Path) -> Resolved<'a> {
    let mut node = &report.tree;
    if !path.starts_with(&node.path) {
        return Resolved::Missing;
    }
    loop {
        if node.path == path {
            return Resolved::Found(node);
        }
        match node
            .children
            .iter()
            .find(|child| path.starts_with(&child.path))
        {
            Some(next) => node = next,
            None => {
                let flattened = node.children.is_empty() && node.directories > 0;
                return if flattened || node.children.len() >= CHILD_CAP {
                    Resolved::Hidden(node)
                } else {
                    Resolved::Missing
                };
            }
        }
    }
}

/// A disk row of a tool: label, path from home, and a folder that may stand in for it.
struct ToolRow {
    pane: Pane,
    label: &'static str,
    path: &'static str,
    stand_in: Option<&'static str>,
}

fn tool_rows() -> Vec<ToolRow> {
    let mut rows = Vec::new();
    if cfg!(target_os = "macos") {
        rows.push(ToolRow {
            pane: Pane::Docker,
            label: "Docker disk image",
            path: "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw",
            stand_in: None,
        });
        for (label, path) in [
            ("Simulators", "Library/Developer/CoreSimulator"),
            ("DerivedData", "Library/Developer/Xcode/DerivedData"),
            (
                "iOS device support",
                "Library/Developer/Xcode/iOS DeviceSupport",
            ),
            ("Xcode archives", "Library/Developer/Xcode/Archives"),
        ] {
            rows.push(ToolRow {
                pane: Pane::Ios,
                label,
                path,
                stand_in: None,
            });
        }
    }
    if cfg!(target_os = "windows") {
        // Docker Desktop's folder is kept as one row, so it stands in for its `wsl` folder.
        rows.push(ToolRow {
            pane: Pane::Docker,
            label: "Docker Desktop data",
            path: "AppData/Local/Docker/wsl",
            stand_in: Some("AppData/Local/Docker"),
        });
    }
    rows
}

/// The tool filter a tool row's label belongs to.
pub(super) fn tool_owner(label: &str) -> Option<Filter> {
    tool_rows()
        .into_iter()
        .find(|row| row.label == label)
        .map(|row| Filter::Tool(row.pane))
}

/// Filter, label, path, policy and the folder that may stand in for the path.
type RuleRow = (
    Filter,
    &'static str,
    PathBuf,
    Option<Policy>,
    Option<PathBuf>,
);

fn push(found: &mut HashMap<Filter, Vec<Match>>, filter: Filter, item: Match) {
    found.entry(filter).or_default().push(item);
}

/// Resolve every rule of this host. Unsplit folders go to `index.not_split`; a filter that
/// missed one or met an unfinished folder lands in `open`.
pub(super) fn collect(
    report: &InventoryReport,
    home: &Path,
    found: &mut HashMap<Filter, Vec<Match>>,
    index: &mut FilterIndex,
    open: &mut HashSet<Filter>,
) {
    let mut rules: Vec<RuleRow> = for_host()
        .map(|rule| {
            let filter = match rule.section {
                Section::Caches => Filter::Packages,
                Section::Models => Filter::AiModels,
                Section::Data => Filter::Archives,
            };
            (
                filter,
                rule.label,
                home.join(rule.path),
                Some(rule.policy),
                None,
            )
        })
        .collect();
    rules.extend(tool_rows().into_iter().map(|row| {
        (
            Filter::Tool(row.pane),
            row.label,
            home.join(row.path),
            Some(Policy::Inspect),
            row.stand_in.map(|path| home.join(path)),
        )
    }));
    for (filter, label, path, policy, stand_in) in rules {
        match resolve(report, &path) {
            Resolved::Found(node) => take(found, index, open, filter, node, label, policy),
            Resolved::Hidden(node) if stand_in.as_deref() == Some(node.path.as_path()) => {
                take(found, index, open, filter, node, label, policy);
            }
            Resolved::Hidden(node) => {
                index.not_split.push((label, node.path.clone()));
                open.insert(filter);
            }
            Resolved::Missing => {}
        }
    }
}

fn take(
    found: &mut HashMap<Filter, Vec<Match>>,
    index: &mut FilterIndex,
    open: &mut HashSet<Filter>,
    filter: Filter,
    node: &DirectoryNode,
    label: &'static str,
    policy: Option<Policy>,
) {
    if node.incomplete {
        open.insert(filter);
    }
    index.named.insert(node.path.clone(), (filter, label));
    push(
        found,
        filter,
        Match {
            path: node.path.clone(),
            bytes: node.disk_bytes(),
            label: Some(label),
            policy,
        },
    );
}
