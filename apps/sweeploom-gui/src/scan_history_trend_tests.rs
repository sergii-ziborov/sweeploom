//! Which Explorer samples are comparable, and what the Change cell says about them.

use super::view::trend_caption;
use super::*;

fn node(path: &str, bytes: u64, incomplete: bool, children: Vec<DirectoryNode>) -> DirectoryNode {
    DirectoryNode {
        path: PathBuf::from(path),
        logical_bytes: bytes,
        allocated_bytes: None,
        files: 1,
        directories: 0,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        category: sweeploom_storage::PathCategory::Unknown,
        children,
        is_file: false,
        incomplete,
    }
}

fn report(errors: u64, capped: bool) -> InventoryReport {
    let tree = node(
        "/root",
        300,
        true,
        vec![
            node("/root/read", 100, false, Vec::new()),
            node("/root/locked", 200, true, Vec::new()),
        ],
    );
    InventoryReport {
        root: "/root".into(),
        tree,
        projects: Vec::new(),
        project_bytes: Vec::new(),
        project_disk_bytes: Vec::new(),
        entries: 3,
        errors,
        capped,
        project_facts: Vec::new(),
        projects_truncated: false,
        walked: Vec::new(),
        git_roots: Vec::new(),
        unread: vec!["/root/locked".into()],
    }
}

fn complete_of(report: &InventoryReport, path: &str) -> bool {
    super::record::explorer_samples(report)
        .into_iter()
        .find(|(item, _, _)| item == Path::new(path))
        .unwrap()
        .1
        .complete
}

#[test]
fn read_folders_stay_comparable_when_a_sibling_could_not_be_read() {
    let report = report(2, false);
    assert!(complete_of(&report, "/root/read"));
    assert!(!complete_of(&report, "/root/locked"));
    assert!(!complete_of(&report, "/root"), "the ancestor stays partial");
}

#[test]
fn a_capped_scan_is_comparable_nowhere() {
    let report = report(0, true);
    assert!(!complete_of(&report, "/root/read"));
}

fn series(points: &[(u64, u64, bool)]) -> Series {
    Series {
        source: Source::Explorer,
        path: "/f".into(),
        points: points
            .iter()
            .map(|&(at, bytes, complete)| Point {
                at,
                usage: DiskUsage {
                    bytes,
                    complete,
                    ..Default::default()
                },
                basis: Basis::Allocated,
            })
            .collect(),
    }
}

#[test]
fn trend_caption_shows_growth_shrinkage_and_a_muted_dash_otherwise() {
    let grew = trend_caption(&series(&[(1, 100, true), (2, 150, true)]), None);
    assert_eq!(grew.0, "+50 B");
    assert_eq!(grew.2, 1);
    let shrank = trend_caption(&series(&[(1, 5000, true), (2, 1000, true)]), None);
    assert!(shrank.0.starts_with('-'));
    assert_eq!(shrank.2, -1);
    let partial = trend_caption(&series(&[(1, 100, true), (2, 10, false)]), None);
    assert_eq!(partial.0, "\u{2014}");
    assert!(partial.1.contains("could not be read"));
    assert_eq!(partial.2, 0);
    let first = trend_caption(&series(&[(1, 100, true)]), None);
    assert_eq!(first.0, "\u{2014}");
    assert!(first.1.starts_with("First scan of this folder."));
    let empty = trend_caption(&series(&[(5, 100, true)]), Some(1));
    assert_eq!(empty.0, "No history");
}

#[test]
fn trend_caption_can_look_at_an_earlier_scan() {
    let points = series(&[(1, 100, true), (2, 300, true), (3, 50, true)]);
    assert_eq!(trend_caption(&points, Some(2)).0, "+200 B");
    assert_eq!(trend_caption(&points, Some(1)).0, "\u{2014}");
}
