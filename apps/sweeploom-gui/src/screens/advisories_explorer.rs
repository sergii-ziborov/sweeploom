//! Pure grouping, filtering and summaries for OSV results.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use sweeploom_osv::{Hit, Kind, Severity};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Grouping {
    #[default]
    Folders,
    Packages,
    Severity,
}

#[derive(Default)]
pub(super) struct ExplorerState {
    pub grouping: Grouping,
    pub search: String,
    pub severity: Option<Severity>,
    pub collapsed: HashSet<String>,
    pub selected: Option<Hit>,
    pub packages: super::packages::State,
}

#[derive(Debug, Default)]
pub(super) struct Summary {
    pub vulnerabilities: usize,
    pub unmaintained: usize,
    pub folders: usize,
    pub severities: BTreeMap<Severity, usize>,
    pub ecosystems: BTreeMap<String, usize>,
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub key: String,
    pub depth: usize,
    pub label: String,
    pub count: usize,
    pub hit: Option<Hit>,
}

#[derive(Default)]
struct Group {
    label: String,
    packages: BTreeMap<String, BTreeMap<String, Hit>>,
}

pub(super) fn severity(hit: &Hit) -> Severity {
    Severity::from_word(&hit.severity)
        .or_else(|| hit.cvss.as_deref().map(sweeploom_osv::band))
        .unwrap_or(Severity::Unknown)
}

pub(super) fn severity_label(value: Severity) -> &'static str {
    match value {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
        Severity::Unknown => "Unknown",
    }
}

pub(super) fn summary(hits: &[Hit]) -> Summary {
    let mut out = Summary::default();
    for value in [
        Severity::Critical,
        Severity::High,
        Severity::Medium,
        Severity::Low,
        Severity::Unknown,
    ] {
        out.severities.insert(value, 0);
    }
    let mut seen = HashSet::new();
    let mut folders = HashSet::new();
    for hit in hits {
        folders.extend(hit.used_in.iter().cloned());
        let identity = identity(hit);
        if !seen.insert(identity) {
            continue;
        }
        if hit.kind == Kind::Unmaintained {
            out.unmaintained += 1;
            continue;
        }
        out.vulnerabilities += 1;
        *out.severities.entry(severity(hit)).or_default() += 1;
        *out.ecosystems.entry(hit.ecosystem.clone()).or_default() += 1;
    }
    out.folders = folders.len();
    out
}

pub(super) fn folder_label(path: &Path, base: &Path) -> String {
    match path.strip_prefix(base) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.to_string_lossy().replace('\\', "/"),
        _ => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
    }
}

pub(super) fn rows(hits: &[Hit], base: &Path, state: &ExplorerState) -> Vec<Row> {
    let filtered: Vec<Hit> = hits
        .iter()
        .filter(|hit| matches(hit, state))
        .cloned()
        .collect();
    let mut groups: BTreeMap<(u8, String), Group> = BTreeMap::new();
    match state.grouping {
        Grouping::Folders => folder_groups(&filtered, base, &mut groups),
        Grouping::Packages => merged_groups(&filtered, state.grouping, &mut groups),
        Grouping::Severity => merged_groups(&filtered, state.grouping, &mut groups),
    }
    flatten(groups, state)
}

fn matches(hit: &Hit, state: &ExplorerState) -> bool {
    if state.severity.is_some_and(|value| severity(hit) != value) {
        return false;
    }
    let query = state.search.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let fields = [
        hit.package.clone(),
        hit.version.clone(),
        hit.ecosystem.clone(),
        hit.id.clone(),
        hit.summary.clone(),
        hit.aliases.join(" "),
        hit.used_in
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(" "),
    ];
    fields
        .iter()
        .any(|field| field.to_lowercase().contains(&query))
}

fn folder_groups(hits: &[Hit], base: &Path, groups: &mut BTreeMap<(u8, String), Group>) {
    for hit in hits {
        let folders = if hit.used_in.is_empty() {
            vec![base.to_path_buf()]
        } else {
            hit.used_in.clone()
        };
        for folder in folders {
            let key = format!("folder:{}", folder.display());
            let group = groups.entry((0, key.clone())).or_insert_with(|| Group {
                label: folder_label(&folder, base),
                ..Group::default()
            });
            let mut occurrence = hit.clone();
            occurrence.used_in = vec![folder];
            insert(group, &occurrence);
        }
    }
}

fn merged_groups(hits: &[Hit], grouping: Grouping, groups: &mut BTreeMap<(u8, String), Group>) {
    let mut merged = BTreeMap::new();
    for hit in hits {
        let entry = merged.entry(identity(hit)).or_insert_with(|| hit.clone());
        entry.used_in.extend(hit.used_in.iter().cloned());
        entry.used_in.sort();
        entry.used_in.dedup();
    }
    for (_, hit) in merged {
        let value = severity(&hit);
        let (rank, label, key) = match grouping {
            Grouping::Packages => (
                0,
                package_label(&hit),
                format!("package:{}", package_key(&hit)),
            ),
            Grouping::Severity => (
                4 - value as u8,
                severity_label(value).to_owned(),
                format!("severity:{value:?}"),
            ),
            Grouping::Folders => unreachable!(),
        };
        let group = groups.entry((rank, key)).or_insert_with(|| Group {
            label,
            ..Group::default()
        });
        insert(group, &hit);
    }
}

fn insert(group: &mut Group, hit: &Hit) {
    group
        .packages
        .entry(package_key(hit))
        .or_default()
        .entry(hit.id.clone())
        .or_insert_with(|| hit.clone());
}

fn flatten(groups: BTreeMap<(u8, String), Group>, state: &ExplorerState) -> Vec<Row> {
    let mut out = Vec::new();
    for ((_, key), group) in groups {
        let count = group.packages.values().map(BTreeMap::len).sum();
        out.push(Row {
            key: key.clone(),
            depth: 0,
            label: group.label,
            count,
            hit: None,
        });
        if state.collapsed.contains(&key) {
            continue;
        }
        for (package, advisories) in group.packages {
            let nested = state.grouping != Grouping::Packages;
            let package_key = if nested {
                format!("{key}/package:{package}")
            } else {
                key.clone()
            };
            let package_label = advisories
                .values()
                .next()
                .map(package_label)
                .unwrap_or_default();
            if nested {
                out.push(Row {
                    key: package_key.clone(),
                    depth: 1,
                    label: package_label,
                    count: advisories.len(),
                    hit: None,
                });
            }
            if state.collapsed.contains(&package_key) {
                continue;
            }
            for (id, hit) in advisories {
                out.push(Row {
                    key: format!("{package_key}/advisory:{id}"),
                    depth: if nested { 2 } else { 1 },
                    label: if hit.summary.is_empty() {
                        id
                    } else {
                        format!("{id} — {}", hit.summary)
                    },
                    count: 1,
                    hit: Some(hit),
                });
            }
        }
    }
    out
}

fn identity(hit: &Hit) -> (String, String, String, String) {
    (
        hit.ecosystem.clone(),
        hit.package.clone(),
        hit.version.clone(),
        hit.id.clone(),
    )
}

fn package_key(hit: &Hit) -> String {
    format!("{}:{}:{}", hit.ecosystem, hit.package, hit.version)
}

fn package_label(hit: &Hit) -> String {
    format!("{} · {} @ {}", hit.ecosystem, hit.package, hit.version)
}

#[cfg(test)]
#[path = "advisories_explorer_tests.rs"]
mod tests;
