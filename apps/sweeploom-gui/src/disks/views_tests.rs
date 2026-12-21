//! Tests of the Disks views' pure helpers: bar geometry, treemap, cluster cells, hints, the
//! classified scan and the small text helpers. Owner: D3.

use std::path::{Path, PathBuf};

use eframe::egui::{Rect, pos2};
use sweeploom_disks::ease::{EaseContext, Hints};
use sweeploom_disks::fake_data::GIB;
use sweeploom_disks::{KeepWhy, Platform, SpaceClass, VerdictSource};

use crate::disks::bar::geom::{self, spans, ticks};
use crate::disks::space::tree::{self, SpaceTree};
use crate::disks::space::treemap::{self, TileKind, geom::squarify};

fn ctx() -> EaseContext {
    EaseContext {
        platform: Platform::Windows,
        volume_root: PathBuf::from("C:\\"),
        home: PathBuf::from("C:\\Users\\me"),
        system_root: Some(PathBuf::from("C:\\Windows")),
        temp: PathBuf::from("C:\\Users\\me\\AppData\\Local\\Temp"),
    }
}

pub(super) fn fake_tree(hints: &Hints) -> SpaceTree {
    let report = sweeploom_disks::fake_tree::report('C').expect("fake scan of C:");
    tree::build(&report, hints, &ctx())
}

#[test]
fn bar_tiny_partitions_get_the_minimum_and_nothing_overflows() {
    let sizes = [16 << 20, 260 << 20, 930 << 30, 750 << 20];
    let all = spans(&sizes, 600.0, geom::MIN_SEG, geom::GAP);
    for (_, w) in &all {
        assert!(*w >= geom::MIN_SEG - 0.001, "{all:?}");
    }
    let end = all.last().map(|(x, w)| x + w).unwrap();
    assert!(end <= 600.001, "{end}");
    // The big one pays for the small ones: it is still by far the widest.
    assert!(all[2].1 > 400.0);
}

#[test]
fn bar_gaps_separate_segments_and_zero_sizes_are_skipped() {
    let all = spans(&[100, 0, 100], 202.0, 10.0, 2.0);
    assert_eq!(all[1].1, 0.0);
    assert!((all[0].1 - 100.0).abs() < 0.01 && (all[2].1 - 100.0).abs() < 0.01);
    assert!((all[2].0 - all[0].1 - 2.0).abs() < 0.01, "{all:?}");
}

#[test]
fn bar_one_partition_fills_and_too_many_share_equally() {
    assert_eq!(spans(&[5], 300.0, 28.0, 2.0), vec![(0.0, 300.0)]);
    let crowded = spans(&[1, 1, 1, 1], 60.0, 28.0, 2.0);
    let widths: Vec<f32> = crowded.iter().map(|(_, w)| *w).collect();
    assert!(widths.iter().all(|w| (w - widths[0]).abs() < 0.001));
    assert!(crowded.last().map(|(x, w)| x + w).unwrap() <= 60.001);
    assert!(spans(&[], 100.0, 28.0, 2.0).is_empty());
}

#[test]
fn bar_ticks_are_round_and_about_five() {
    let gib = 1u64 << 30;
    let t = ticks(931 * gib, gib, 5);
    assert!((4..=6).contains(&t.len()), "{t:?}");
    assert_eq!(t[0].1, 0);
    assert_eq!(t[1].1 % (100 * gib), 0);
    assert!(ticks(0, gib, 5).is_empty());
}

fn area(rect: &Rect) -> f64 {
    f64::from(rect.width()) * f64::from(rect.height())
}

#[test]
fn treemap_areas_are_proportional_inside_the_rect_and_do_not_overlap() {
    let frame = Rect::from_min_max(pos2(0.0, 0.0), pos2(640.0, 400.0));
    let weights = [500.0, 300.0, 120.0, 60.0, 15.0, 5.0];
    let rects = squarify(&weights, frame);
    let total: f64 = weights.iter().sum();
    for (rect, weight) in rects.iter().zip(weights) {
        let want = weight / total * area(&frame);
        assert!(
            (area(rect) - want).abs() <= want * 0.01 + 0.5,
            "{rect:?} {want}"
        );
        assert!(frame.expand(0.01).contains_rect(*rect), "{rect:?}");
    }
    for (a, rect) in rects.iter().enumerate() {
        for other in &rects[a + 1..] {
            let overlap = rect.intersect(*other);
            assert!(
                overlap.width() <= 0.01 || overlap.height() <= 0.01,
                "{rect:?} {other:?}"
            );
        }
    }
    assert_eq!(rects, squarify(&weights, frame));
}

#[test]
fn treemap_zero_weights_get_no_area_and_empty_input_is_fine() {
    let frame = Rect::from_min_max(pos2(10.0, 10.0), pos2(110.0, 60.0));
    let rects = squarify(&[0.0, 4.0, 0.0, 1.0], frame);
    assert_eq!(area(&rects[0]), 0.0);
    assert_eq!(area(&rects[2]), 0.0);
    assert!((area(&rects[1]) + area(&rects[3]) - area(&frame)).abs() < 1.0);
    assert!(squarify(&[], frame).is_empty());
    let zero = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::Vec2::ZERO);
    assert_eq!(squarify(&[1.0], zero), vec![zero]);
}

#[test]
fn treemap_layout_caps_tiles_merges_the_rest_and_keeps_loose_files() {
    let tree = fake_tree(&Hints::default());
    let frame = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 500.0));
    let tiles = treemap::layout(&tree.root, frame);
    let top: Vec<_> = tiles.iter().filter(|t| t.depth == 1).collect();
    assert!(top.len() <= 41);
    assert!(top.iter().any(|t| t.name == "Users" && t.zoomable));
    assert!(
        tiles
            .iter()
            .all(|t| frame.expand(0.5).contains_rect(t.rect))
    );
    let inner = tiles.iter().filter(|t| t.depth == 2).count();
    assert!(inner > 0);
    // 50 children under one folder: 40 tiles and "10 more".
    let mut wide = tree.root.clone();
    wide.kids = (0..50)
        .map(|n| {
            let mut kid = wide_kid(n);
            kid.bytes = 1000 - n as u64;
            kid
        })
        .collect();
    wide.bytes = wide.kids.iter().map(|k| k.bytes).sum();
    let tiles = treemap::layout(&wide, frame);
    let top: Vec<_> = tiles.iter().filter(|t| t.depth == 1).collect();
    assert_eq!(top.len(), 41);
    assert!(top.iter().any(|t| t.kind == TileKind::More(10)));
}

#[test]
fn every_rendered_directory_with_children_can_be_opened() {
    let tree = fake_tree(&Hints::default());
    let frame = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 500.0));
    let tiles = treemap::layout(&tree.root, frame);
    let nested = tiles
        .iter()
        .find(|tile| tile.depth == 2 && tile.name == "me")
        .unwrap();
    assert!(nested.zoomable, "a depth-2 directory must open on click");
    assert!(
        tiles
            .iter()
            .any(|tile| tile.name == "Public" && !tile.zoomable)
    );
    assert!(
        tiles
            .iter()
            .any(|tile| tile.kind == TileKind::File && !tile.zoomable)
    );
}

fn wide_kid(n: usize) -> tree::SNode {
    let path = PathBuf::from(format!("C:\\wide\\{n}"));
    tree::SNode {
        name: n.to_string(),
        key: format!("c:/wide/{n}"),
        path,
        bytes: 0,
        is_file: true,
        verdict: sweeploom_disks::Verdict {
            class: SpaceClass::Review,
            reason: String::new(),
            source: VerdictSource::Default,
        },
        kids: Vec::new(),
    }
}

#[test]
fn the_classified_scan_adds_up_and_the_summary_fills_the_volume() {
    let tree = fake_tree(&Hints::default());
    let scanned = tree.totals.scanned();
    let want = 600 * GIB;
    assert!(scanned.abs_diff(want) < want / 100, "{scanned}");
    let snapshot = sweeploom_disks::fake::FakeBackend::new();
    let snapshot = sweeploom_disks::DiskBackend::snapshot(&snapshot).unwrap();
    let c = crate::disks::view_state::volumes(&snapshot)
        .into_iter()
        .find(|v| v.volume.letters == ['C'])
        .unwrap();
    let rows = tree::summary(&tree, c.volume);
    let total: u64 = rows.iter().map(|(_, bytes)| *bytes).sum();
    assert_eq!(total, c.volume.total);
    let measured = rows
        .iter()
        .find(|(c, _)| *c == SpaceClass::Unmeasured)
        .unwrap()
        .1;
    assert!(measured > 10 * GIB && measured < 14 * GIB, "{measured}");
}

#[test]
fn easy_items_name_the_cleanup_targets_and_hard_keeps_stay_keep() {
    let hints = Hints::new(vec![(
        PathBuf::from("C:\\Windows\\WinSxS"),
        SpaceClass::Easy,
        "Cleanup: wrong".to_owned(),
    )]);
    let tree = fake_tree(&hints);
    let easy = tree::easy_items(&tree, 200);
    let names: Vec<&str> = easy.iter().map(|item| item.name.as_str()).collect();
    for want in ["$Recycle.Bin", "Windows.old", "Temp", "npm-cache", "target"] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    assert!(!names.contains(&"WinSxS"));
    let sxs = tree::find(&tree.root, Path::new("C:\\Windows\\WinSxS")).unwrap();
    assert_eq!(sxs.verdict.class, SpaceClass::Keep(KeepWhy::System));
    assert_eq!(sxs.verdict.source, VerdictSource::HardRule);
    let installer = tree::find(&tree.root, Path::new("c:/windows/installer")).unwrap();
    assert_eq!(installer.verdict.class, SpaceClass::Keep(KeepWhy::System));
    let sizes: Vec<u64> = easy.iter().map(|item| item.bytes).collect();
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
    assert!(tree::easy_items(&tree, 3).len() <= 3);
}

#[test]
fn chain_walks_from_the_root_and_find_ignores_case() {
    let tree = fake_tree(&Hints::default());
    let chain = tree::chain(&tree.root, Path::new("C:\\Users\\me"));
    let names: Vec<&str> = chain.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["C:", "Users", "me"]);
    assert_eq!(tree::chain(&tree.root, Path::new("C:\\nope")).len(), 1);
    assert!(tree::find(&tree.root, Path::new("c:/USERS")).is_some());
    assert!(tree::find(&tree.root, Path::new("C:\\Users\\ghost")).is_none());
    assert_eq!(tree::name_of(Path::new("C:\\a\\b\\")), "b");
}
