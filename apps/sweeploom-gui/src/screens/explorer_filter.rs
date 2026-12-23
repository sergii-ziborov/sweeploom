//! Explorer filters: what each chip shows, worked out from the saved scan alone.
//!
//! Nothing here reads the disk. One pass over the tree and a lookup per catalog rule give
//! every filter its outermost matches, so no folder is counted twice inside one filter.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, InventoryReport, PathCategory};
use sweeploom_workstation::catalog::{Policy, Section, for_host};

use crate::native_cleanup::Pane;

#[path = "explorer_kind.rs"]
mod kind;
#[path = "explorer_filter_rules.rs"]
mod rules;
#[path = "explorer_filter_walk.rs"]
mod walk;
pub(crate) use kind::{KindCtx, kind_label};
use walk::Walk;

/// What the chip row selects.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Filter {
    All,
    BuildOutput,
    Projects,
    Packages,
    Caches,
    AiModels,
    Archives,
    /// Docker or Xcode: disk rows from the scan, objects from the tool's own CLI.
    Tool(Pane),
}

impl Filter {
    /// Chip order. Docker and Xcode last; the store edition and other OSes drop them.
    pub(crate) fn chips() -> Vec<Self> {
        let mut chips = vec![
            Self::All,
            Self::BuildOutput,
            Self::Projects,
            Self::Packages,
            Self::Caches,
            Self::AiModels,
            Self::Archives,
        ];
        if !crate::edition::STORE {
            chips.push(Self::Tool(Pane::Docker));
            if cfg!(target_os = "macos") {
                chips.push(Self::Tool(Pane::Ios));
            }
        }
        chips
    }

    /// Chip text without a size.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::BuildOutput => "Build output",
            Self::Projects => "Projects",
            Self::Packages => "Packages",
            Self::Caches => "Caches",
            Self::AiModels => "AI models",
            Self::Archives => "Archives",
            Self::Tool(Pane::Docker) => "Docker",
            Self::Tool(_) => "Xcode",
        }
    }
}

/// One folder (or file) a filter shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Match {
    pub path: PathBuf,
    pub bytes: u64,
    /// The catalog rule's name, when a rule found it.
    pub label: Option<&'static str>,
    pub policy: Option<Policy>,
}

/// Every filter's matches and totals for one scan.
#[derive(Debug, Default)]
pub(crate) struct FilterIndex {
    pub matches: HashMap<Filter, Vec<Match>>,
    /// Bytes on disk, and whether every part of the filter was in the scan.
    pub totals: HashMap<Filter, (u64, bool)>,
    /// Catalog locations the scan did not split out, with the filter they belong to.
    pub not_split: Vec<(&'static str, PathBuf)>,
    /// Which filter and rule name each rule match came from, by path, for the Kind column.
    pub named: HashMap<PathBuf, (Filter, &'static str)>,
}

const APP_CACHES: [&str; 5] = [
    "inetcache",
    "code cache",
    "gpucache",
    "shadercache",
    "cacheddata",
];
const ARCHIVE_EXTENSIONS: [&str; 14] = [
    "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "zst", "iso", "dmg", "img", "vhd", "vhdx", "msi",
];

pub(super) fn is_app_cache(node: &DirectoryNode) -> bool {
    let name = file_name(&node.path).to_ascii_lowercase();
    node.category == PathCategory::Cache || APP_CACHES.contains(&name.as_str())
}

pub(super) fn is_archive_file(node: &DirectoryNode) -> bool {
    node.is_file
        && node
            .path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ARCHIVE_EXTENSIONS
                    .iter()
                    .any(|a| ext.eq_ignore_ascii_case(a))
            })
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Sorted by path, with every match that sits inside an earlier one dropped.
fn outermost(matches: &mut Vec<Match>) {
    matches.sort_by(|left, right| left.path.cmp(&right.path));
    let mut kept: Vec<Match> = Vec::with_capacity(matches.len());
    for item in matches.drain(..) {
        if kept
            .last()
            .is_none_or(|last| !item.path.starts_with(&last.path))
        {
            kept.push(item);
        }
    }
    *matches = kept;
}

/// One pass over the tree plus a lookup per catalog rule.
pub(crate) fn build(report: &InventoryReport, home: &Path) -> FilterIndex {
    let mut index = FilterIndex::default();
    let mut found: HashMap<Filter, Vec<Match>> = HashMap::new();
    let mut open: HashSet<Filter> = HashSet::new();
    rules::collect(report, home, &mut found, &mut index, &mut open);
    let mut walk = Walk {
        projects: report.projects.iter().cloned().collect(),
        covered: found
            .values()
            .flatten()
            .map(|item| item.path.clone())
            .collect(),
        holders: found
            .values()
            .flatten()
            .flat_map(|item| item.path.ancestors().skip(1).map(Path::to_path_buf))
            .collect(),
        home: home.to_path_buf(),
        root: report.root.clone(),
        out: Vec::new(),
        seen_projects: HashSet::new(),
        open: HashSet::new(),
    };
    walk.visit(&report.tree, false, false);
    // A project of the scan the tree does not list: its folders and itself are missing.
    if report
        .projects
        .iter()
        .any(|project| !walk.seen_projects.contains(project))
    {
        walk.open.insert(Filter::Projects);
        walk.open.insert(Filter::BuildOutput);
    }
    open.extend(std::mem::take(&mut walk.open));
    let walked = std::mem::take(&mut walk.out);
    for (filter, item) in walked {
        found.entry(filter).or_default().push(item);
    }
    for (filter, mut list) in found {
        outermost(&mut list);
        let bytes = list.iter().map(|item| item.bytes).sum();
        let complete = !report.capped && !open.contains(&filter);
        if filter == Filter::Caches {
            for item in &list {
                index.named.insert(item.path.clone(), (filter, ""));
            }
        }
        index.totals.insert(filter, (bytes, complete));
        index.matches.insert(filter, list);
    }
    index
}

impl FilterIndex {
    /// The Kind column's inputs for `report`.
    pub(crate) fn ctx<'a>(&'a self, report: &'a InventoryReport) -> KindCtx<'a> {
        KindCtx {
            projects: &report.projects,
            git: &report.git_roots,
            named: &self.named,
        }
    }

    /// `Not split out in this scan: Gradle cache (inside ~/.gradle), …`, if anything was missed
    /// for `filter`.
    pub(crate) fn footnote(&self, filter: Filter, home: &Path) -> Option<String> {
        let own: Vec<String> = self
            .not_split
            .iter()
            .filter(|(label, _)| self.owner(label) == Some(filter))
            .map(|(label, path)| format!("{label} (inside {})", crate::format::tilde(path, home)))
            .collect();
        (!own.is_empty()).then(|| format!("Not split out in this scan: {}", own.join(", ")))
    }

    fn owner(&self, label: &str) -> Option<Filter> {
        for_host()
            .find(|rule| rule.label == label)
            .map(|rule| match rule.section {
                Section::Caches => Filter::Packages,
                Section::Models => Filter::AiModels,
                Section::Data => Filter::Archives,
            })
            .or_else(|| rules::tool_owner(label))
    }
}

#[cfg(test)]
#[path = "explorer_filter_tests.rs"]
mod tests;
