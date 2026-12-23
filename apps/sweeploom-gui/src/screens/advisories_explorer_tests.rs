use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sweeploom_osv::{Hit, Kind, Severity};

use super::*;

fn hit(id: &str, package: &str, severity: &str, folders: &[&str]) -> Hit {
    Hit {
        package: package.to_owned(),
        version: "1.0.0".to_owned(),
        ecosystem: "npm".to_owned(),
        source: "package-lock.json".to_owned(),
        id: id.to_owned(),
        summary: format!("Summary for {id}"),
        description: "Long explanation".to_owned(),
        references: vec!["https://example.com/advisory".to_owned()],
        severity: severity.to_owned(),
        aliases: vec!["CVE-2026-0001".to_owned()],
        fixed: vec!["1.0.1".to_owned()],
        detailed: true,
        used_in: folders.iter().map(|path| PathBuf::from(path)).collect(),
        ..Hit::default()
    }
}

fn state(grouping: Grouping) -> ExplorerState {
    ExplorerState {
        grouping,
        ..ExplorerState::default()
    }
}

#[test]
fn summary_deduplicates_findings_and_separates_notices_and_unknown() {
    let mut vulnerability = hit("GHSA-1", "left-pad", "HIGH", &["/work/a", "/work/b"]);
    let duplicate = vulnerability.clone();
    vulnerability.kind = Kind::Vulnerability;
    let mut notice = hit("RUSTSEC-1", "old", "", &["/work/a"]);
    notice.kind = Kind::Unmaintained;
    let unknown = hit("GHSA-2", "mystery", "", &["/work/c"]);
    let summary = summary(&[duplicate, vulnerability, notice, unknown]);

    assert_eq!(summary.vulnerabilities, 2);
    assert_eq!(summary.unmaintained, 1);
    assert_eq!(summary.folders, 3);
    assert_eq!(summary.severities[&Severity::Unknown], 1);
    assert_eq!(summary.severities[&Severity::High], 1);
    assert_eq!(summary.ecosystems["npm"], 2);
}

#[test]
fn folder_labels_are_relative_and_the_root_keeps_its_name() {
    assert_eq!(folder_label(Path::new("/work"), Path::new("/work")), "work");
    assert_eq!(folder_label(Path::new("/work/a"), Path::new("/work")), "a");
    assert_eq!(
        folder_label(Path::new("/work/a/service"), Path::new("/work")),
        "a/service"
    );
}

#[test]
fn folders_keep_occurrences_while_packages_deduplicate_and_merge_usage() {
    let a = hit("GHSA-1", "left-pad", "HIGH", &["/work/a"]);
    let b = hit("GHSA-1", "left-pad", "HIGH", &["/work/b"]);
    let base = Path::new("/work");
    let folders = rows(&[a.clone(), b.clone()], base, &state(Grouping::Folders));
    assert!(folders.iter().any(|row| row.label == "a" && row.depth == 0));
    assert!(folders.iter().any(|row| row.label == "b" && row.depth == 0));
    assert_eq!(folders.iter().filter(|row| row.hit.is_some()).count(), 2);

    let packages = rows(&[a, b], base, &state(Grouping::Packages));
    assert_eq!(packages.iter().filter(|row| row.hit.is_some()).count(), 1);
    let advisory = packages.iter().find(|row| row.hit.is_some()).unwrap();
    assert_eq!(advisory.hit.as_ref().unwrap().used_in.len(), 2);
}

#[test]
fn every_grouping_has_stable_keys_regardless_of_hit_order() {
    let a = hit("GHSA-1", "left-pad", "HIGH", &["/work/a"]);
    let b = hit("GHSA-2", "other", "LOW", &["/work/b"]);
    for grouping in [Grouping::Folders, Grouping::Packages, Grouping::Severity] {
        let mut view = state(grouping);
        let forward = rows(&[a.clone(), b.clone()], Path::new("/work"), &view);
        let reversed = rows(&[b.clone(), a.clone()], Path::new("/work"), &view);
        let forward_keys: HashSet<_> = forward.iter().map(|row| row.key.clone()).collect();
        let reverse_keys: HashSet<_> = reversed.iter().map(|row| row.key.clone()).collect();
        assert_eq!(forward_keys, reverse_keys);
        view.collapsed = forward
            .iter()
            .filter(|row| row.depth == 0)
            .map(|row| row.key.clone())
            .collect();
        let collapsed = rows(&[b.clone(), a.clone()], Path::new("/work"), &view);
        let expected: HashSet<_> = forward
            .iter()
            .filter(|row| row.depth == 0)
            .map(|row| row.key.clone())
            .collect();
        let actual: HashSet<_> = collapsed.iter().map(|row| row.key.clone()).collect();
        assert_eq!(actual, expected);
        assert!(collapsed.iter().all(|row| row.hit.is_none()));
    }
}

#[test]
fn search_checks_paths_packages_ids_aliases_and_summaries() {
    let item = hit("GHSA-1", "left-pad", "HIGH", &["/work/repoA"]);
    for query in [
        "repoa",
        "left-PAD",
        "1.0.0",
        "ghsa-1",
        "cve-2026",
        "summary for",
    ] {
        let mut view = state(Grouping::Folders);
        view.search = query.to_owned();
        assert_eq!(
            rows(std::slice::from_ref(&item), Path::new("/work"), &view)
                .iter()
                .filter(|row| row.hit.is_some())
                .count(),
            1,
            "{query}"
        );
    }
    let mut view = state(Grouping::Folders);
    view.search = "no-match".to_owned();
    assert!(rows(&[item], Path::new("/work"), &view).is_empty());
}

#[test]
fn severity_filter_keeps_unknown_separate_and_can_be_cleared() {
    let high = hit("GHSA-1", "left-pad", "HIGH", &["/work/a"]);
    let unknown = hit("GHSA-2", "mystery", "", &["/work/a"]);
    let mut view = state(Grouping::Severity);
    view.severity = Some(Severity::Unknown);
    let filtered = rows(&[high.clone(), unknown.clone()], Path::new("/work"), &view);
    assert_eq!(filtered.iter().filter(|row| row.hit.is_some()).count(), 1);
    assert_eq!(filtered[0].label, "Unknown");
    view.severity = None;
    assert_eq!(
        rows(&[high, unknown], Path::new("/work"), &view)
            .iter()
            .filter(|row| row.hit.is_some())
            .count(),
        2
    );
}

#[test]
fn severity_groups_order_critical_first_and_unknown_last() {
    let hits = vec![
        hit("GHSA-1", "low", "LOW", &["/work/a"]),
        hit("GHSA-2", "unknown", "", &["/work/a"]),
        hit("GHSA-3", "critical", "CRITICAL", &["/work/a"]),
    ];
    let view = rows(&hits, Path::new("/work"), &state(Grouping::Severity));
    let labels: Vec<_> = view
        .iter()
        .filter(|row| row.depth == 0)
        .map(|row| row.label.as_str())
        .collect();
    assert_eq!(labels, ["Critical", "Low", "Unknown"]);
}

#[test]
fn summary_uses_cvss_when_the_database_word_is_missing() {
    let mut item = hit("GHSA-1", "left-pad", "", &["/work/a"]);
    item.cvss = Some("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H".to_owned());
    let summary = summary(&[item]);
    assert_eq!(summary.severities[&Severity::Critical], 1);
}
