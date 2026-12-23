use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, PathCategory};

use super::*;

fn node(path: &str, bytes: u64, children: Vec<DirectoryNode>) -> DirectoryNode {
    DirectoryNode {
        path: PathBuf::from(path),
        logical_bytes: bytes,
        allocated_bytes: None,
        files: 3,
        directories: children.len() as u64,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        category: PathCategory::Unknown,
        children,
        is_file: false,
        incomplete: false,
    }
}

fn opts() -> Opts {
    Opts {
        rings: 3,
        min_sweep: TAU / 360.0,
        max_children: 24,
        volume: None,
    }
}

fn windows() -> DirectoryNode {
    node(
        "C:\\",
        100_000,
        vec![
            node(
                "C:\\Users",
                85_000,
                vec![node(
                    "C:\\Users\\Me",
                    84_900,
                    vec![
                        node("C:\\Users\\Me\\Docs", 50_000, vec![]),
                        node("C:\\Users\\Me\\AppData", 34_900, vec![]),
                    ],
                )],
            ),
            node("C:\\Windows", 15_000, vec![]),
        ],
    )
}

fn ring(layout: &Layout, ring: usize) -> Vec<&Arc> {
    let mut arcs: Vec<&Arc> = layout.arcs.iter().filter(|arc| arc.ring == ring).collect();
    arcs.sort_by(|left, right| left.start.total_cmp(&right.start));
    arcs
}

#[test]
fn a_dominant_chain_collapses_into_one_arc_and_its_children_fill_the_next_ring() {
    let laid = layout(&windows(), &opts());
    assert_eq!(laid.centre_label, "C:\\", "two big children keep the root");
    let first = ring(&laid, 0);
    assert_eq!(first[0].label, "Users › Me");
    assert_eq!(first[0].path.as_deref(), Some(Path::new("C:\\Users\\Me")));
    let second = ring(&laid, 1);
    let labels: Vec<&str> = second.iter().map(|arc| arc.label.as_str()).collect();
    assert_eq!(labels, ["Docs", "AppData"]);
}

#[test]
fn a_root_with_one_child_names_both_in_the_centre() {
    let root = node(
        "C:\\",
        10_000,
        vec![node(
            "C:\\A",
            10_000,
            vec![
                node("C:\\A\\x", 6_000, vec![]),
                node("C:\\A\\y", 4_000, vec![]),
            ],
        )],
    );
    let laid = layout(&root, &opts());
    assert_eq!(laid.centre_label, "C:\\ › A");
    assert_eq!(ring(&laid, 0).len(), 2);
}

#[test]
fn ring_zero_sweeps_sum_to_the_full_circle() {
    let laid = layout(&windows(), &opts());
    let sum: f32 = ring(&laid, 0).iter().map(|arc| arc.end - arc.start).sum();
    assert!((sum - TAU).abs() < 1e-4, "{sum}");
}

#[test]
fn children_start_and_end_exactly_where_their_parent_does() {
    let laid = layout(&windows(), &opts());
    for (index, parent) in laid.arcs.iter().enumerate() {
        let kids: Vec<&Arc> = laid
            .arcs
            .iter()
            .filter(|arc| arc.parent == Some(index))
            .collect();
        if kids.is_empty() {
            continue;
        }
        let mut kids = kids;
        kids.sort_by(|left, right| left.start.total_cmp(&right.start));
        assert_eq!(kids[0].start, parent.start);
        assert_eq!(kids[kids.len() - 1].end, parent.end);
    }
}

#[test]
fn arcs_of_a_ring_never_overlap() {
    let laid = layout(&windows(), &opts());
    for index in 0..3 {
        let arcs = ring(&laid, index);
        for pair in arcs.windows(2) {
            assert!(pair[1].start >= pair[0].end - 1e-6);
        }
    }
}

#[test]
fn hundreds_of_tiny_items_merge_into_one_other_arc() {
    let mut kids: Vec<DirectoryNode> = (0..300)
        .map(|index| node(&format!("/r/t{index}"), 1, vec![]))
        .collect();
    kids.push(node("/r/big", 10_000, vec![]));
    let laid = layout(&node("/r", 10_300, kids), &opts());
    let arcs = ring(&laid, 0);
    assert_eq!(arcs.len(), 2);
    assert_eq!(arcs[0].label, "big");
    assert_eq!(arcs[1].label, "Other (300 items)");
    let narrow = arcs
        .iter()
        .filter(|arc| arc.end - arc.start < opts().min_sweep)
        .count();
    assert!(narrow <= 1, "at most one arc under a degree per parent");
}

#[test]
fn loose_files_get_their_own_arc_when_they_are_wide_enough() {
    let root = node("/r", 10_000, vec![node("/r/dir", 6_000, vec![])]);
    let laid = layout(&root, &opts());
    let arcs = ring(&laid, 0);
    assert_eq!(arcs[1].label, "Files");
    assert_eq!(arcs[1].bytes, 4_000);
    let tiny = node(
        "/r",
        10_000,
        vec![node("/r/a", 5_000, vec![]), node("/r/b", 4_999, vec![])],
    );
    let merged = layout(&tiny, &opts());
    assert_eq!(ring(&merged, 0).last().unwrap().label, "Other");
}

#[test]
fn a_whole_volume_adds_not_read_and_free_and_still_closes_the_circle() {
    let root = node(
        "C:\\",
        600,
        vec![node("C:\\a", 400, vec![]), node("C:\\b", 200, vec![])],
    );
    let laid = layout(
        &root,
        &Opts {
            volume: Some((1_000, 300)),
            ..opts()
        },
    );
    assert!(laid.mixed);
    let arcs = ring(&laid, 0);
    let kinds: Vec<Kind> = arcs.iter().map(|arc| arc.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Folder, Kind::Folder, Kind::Unread, Kind::Free]
    );
    let sum: f32 = arcs.iter().map(|arc| arc.end - arc.start).sum();
    assert!((sum - TAU).abs() < 1e-4);
    assert_eq!(arcs[3].end, -FRAC_PI_2 + TAU);
    let free = layout(
        &root,
        &Opts {
            volume: Some((500, 300)),
            ..opts()
        },
    );
    assert!(!free.mixed, "more scanned than the volume has room for");
}

#[test]
fn labels_and_radii_are_what_the_painter_needs() {
    assert_eq!(root_label(Path::new("C:\\")), "C:\\");
    assert_eq!(root_label(Path::new("C:\\Users")), "Users");
    assert_eq!(root_label(Path::new("/")), "/");
    assert_eq!(root_label(Path::new("\\\\?\\D:\\")), "D:\\");
    for rings in [3, 4] {
        let all = radii(300.0, rings);
        assert_eq!(all.len(), rings);
        assert!((all[0].0 - 90.0).abs() < 1e-3);
        for pair in all.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
        assert_eq!(all[rings - 1].1, 300.0);
    }
}

#[test]
fn a_hit_at_the_middle_of_an_arc_and_at_the_very_end_finds_it() {
    let laid = layout(&windows(), &opts());
    let first = ring(&laid, 0)[0];
    let mid = (first.start + first.end) / 2.0;
    let found = hit(&laid, mid, 0).unwrap();
    assert_eq!(laid.arcs[found].label, first.label);
    let last = hit(&laid, -FRAC_PI_2 + TAU - 1e-4, 0).unwrap();
    assert_eq!(laid.arcs[last].label, "Windows");
    assert!(hit(&laid, mid, 3).is_none());
}

#[test]
fn an_empty_tree_has_no_arcs() {
    let laid = layout(&node("/empty", 0, vec![]), &opts());
    assert!(laid.arcs.is_empty());
    assert_eq!(laid.centre_label, "empty");
}

#[test]
fn breadcrumbs_merge_compacted_chains_and_the_caption_is_one_line() {
    let root = windows();
    let trail = breadcrumbs(&root, Some(Path::new("C:\\Users\\Me")), TAU / 360.0, false);
    let names: Vec<&str> = trail.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["C:\\", "Users › Me"]);
    assert_eq!(trail[0].1, None);
    let laid = layout(&root, &opts());
    let arc = ring(&laid, 0)[0];
    let line = caption(arc, 100_000, "C:\\");
    assert_eq!(
        line,
        "Users › Me · 83.0 KB · 85.0% of C:\\ · 3 files"
            .replace("83.0 KB", &crate::format::format_bytes(85_000))
    );
}

#[test]
fn the_root_breadcrumb_follows_the_centre_the_map_draws() {
    let root = windows();
    // Without Free space the centre merges the chain; with it, the first ring starts at the root.
    let plain = breadcrumbs(&root, None, TAU / 360.0, false);
    let mixed = breadcrumbs(&root, None, TAU / 360.0, true);
    let volume = Some((1_000_000, 500_000));
    assert!(is_mixed(&root, volume));
    let drawn = layout(&root, &Opts { volume, ..opts() });
    assert_eq!(mixed[0].0, drawn.centre_label);
    assert_eq!(plain[0].0, layout(&root, &opts()).centre_label);
}
