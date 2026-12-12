//! More tests of the Disks views: Layout cells, hints and the small text helpers. Owner: D3.

use std::path::{Path, PathBuf};

use eframe::egui::{Rect, pos2};
use sweeploom_disks::clusters::BINS;
use sweeploom_disks::ease::Hints;
use sweeploom_disks::fake_data::d_id;
use sweeploom_disks::{ClusterMap, KeepWhy, Placement, Run, SpaceClass, VolumeId};

use super::views_tests::fake_tree;
use crate::disks::layout_view::cells;
use crate::disks::view_state::{hints, short_date, thousands};
use crate::widgets::fit::Tier;

fn volume_map(total: u64, files: Vec<Placement>) -> ClusterMap {
    ClusterMap {
        volume: VolumeId("v".into()),
        total_clusters: total,
        cluster_bytes: 4096,
        bins: None,
        mft: None,
        files,
        sampled: 0,
        skipped: 0,
        taken_ms: 1,
    }
}

fn file(class: SpaceClass, runs: Vec<Run>, fragments: u32) -> Placement {
    Placement {
        path: PathBuf::from("D:\\f"),
        bytes: 1,
        class,
        runs,
        fragments,
    }
}

#[test]
fn the_grid_fits_the_map_card_at_the_minimum_and_the_largest_window() {
    let small = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(604.0, 372.0));
    let (cell, gap) = cells::cell_size(Tier::Tight);
    let (cols, rows) = cells::grid(small, cell, gap);
    assert_eq!((cols, rows), (75, 46));
    assert!(cols as f32 * (cell + gap) - gap <= small.width());
    let big = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(1084.0, 612.0));
    let (cell, gap) = cells::cell_size(Tier::Roomy);
    let (cols, rows) = cells::grid(big, cell, gap);
    assert_eq!((cols, rows), (108, 61));
    assert_eq!(
        cells::grid(
            Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::Vec2::ZERO),
            9.0,
            1.0
        ),
        (1, 1)
    );
}

#[test]
fn cells_map_back_from_a_pointer_and_rebinned_counts_match() {
    let origin = pos2(100.0, 50.0);
    let dims = (10, 4);
    let rect = cells::cell_rect(origin, dims.0, 13, 9.0, 1.0);
    assert_eq!(rect.min, pos2(130.0, 60.0));
    assert_eq!(
        cells::cell_at(origin, dims, rect.center(), 9.0, 1.0),
        Some(13)
    );
    assert_eq!(
        cells::cell_at(origin, dims, pos2(99.0, 60.0), 9.0, 1.0),
        None
    );
    assert_eq!(
        cells::cell_at(origin, dims, pos2(100.0, 91.0), 9.0, 1.0),
        None
    );
    let rebinned = sweeploom_disks::clusters::rebin(&vec![255; BINS], dims.0 * dims.1);
    assert_eq!(rebinned.len(), 40);
}

#[test]
fn easy_beats_review_on_a_tie_and_thin_coverage_paints_nothing() {
    let on = cells::Overlays::default();
    // 1,000 clusters in 10 cells: 100 per cell.
    let both = vec![
        file(
            SpaceClass::Easy,
            vec![Run {
                lcn: 0,
                clusters: 50,
            }],
            1,
        ),
        file(
            SpaceClass::Review,
            vec![Run {
                lcn: 0,
                clusters: 50,
            }],
            1,
        ),
        file(
            SpaceClass::Review,
            vec![Run {
                lcn: 200,
                clusters: 1,
            }],
            1,
        ),
        file(
            SpaceClass::Easy,
            vec![Run {
                lcn: 300,
                clusters: 1,
            }],
            1,
        ),
    ];
    let map = volume_map(1000, both);
    let cov = cells::coverage(&map, 10);
    assert_eq!(cells::cell_class(&cov, 0, 100, &on), Some(SpaceClass::Easy));
    assert_eq!(
        cells::cell_class(&cov, 2, 100, &on),
        Some(SpaceClass::Review)
    );
    assert_eq!(cells::cell_class(&cov, 3, 100, &on), Some(SpaceClass::Easy));
    assert_eq!(cells::cell_class(&cov, 5, 100, &on), None);
    // Under 1 % of a bigger cell: not painted.
    assert_eq!(cells::cell_class(&cov, 2, 1000, &on), None);
    let no_easy = cells::Overlays { easy: false, ..on };
    assert_eq!(
        cells::cell_class(&cov, 0, 100, &no_easy),
        Some(SpaceClass::Review)
    );
}

#[test]
fn only_files_in_many_fragments_outline_their_cells() {
    let few = file(
        SpaceClass::Easy,
        vec![Run {
            lcn: 0,
            clusters: 10,
        }],
        8,
    );
    let many = file(
        SpaceClass::Review,
        vec![
            Run {
                lcn: 500,
                clusters: 10,
            },
            Run {
                lcn: 900,
                clusters: 10,
            },
        ],
        9,
    );
    let cov = cells::coverage(&volume_map(1000, vec![few, many]), 10);
    let outlined: Vec<usize> = (0..10).filter(|c| cov.frag[*c]).collect();
    assert_eq!(outlined, [5, 9]);
}

#[test]
fn hints_follow_the_spec_for_review_rows_and_native_words() {
    let native = [
        (PathBuf::from("C:\\a"), 1, "Suggested"),
        (PathBuf::from("C:\\b"), 1, "Stale"),
        (PathBuf::from("C:\\c"), 1, "In use"),
        (PathBuf::from("C:\\d"), 1, "Whatever"),
    ];
    let items = hints::from_verdicts(&native);
    let classes: Vec<SpaceClass> = items.iter().map(|item| item.1).collect();
    assert_eq!(
        classes,
        [
            SpaceClass::Easy,
            SpaceClass::Review,
            SpaceClass::Keep(KeepWhy::Apps)
        ]
    );
    for word in ["Suggested", "Safe", "Unused"] {
        assert_eq!(hints::word_class(word).unwrap().0, SpaceClass::Easy);
    }
    for word in ["Review", "Stale", "Old"] {
        assert_eq!(hints::word_class(word).unwrap().0, SpaceClass::Review);
    }
    for word in ["Keep", "In use", "Protected", "Booted"] {
        assert_eq!(
            hints::word_class(word).unwrap().0,
            SpaceClass::Keep(KeepWhy::Apps)
        );
    }
}

#[test]
fn hints_are_rebuilt_only_when_the_stamp_changes() {
    let mut app = crate::app::for_tests();
    hints::ensure(&mut app, 0.0);
    let first = app
        .disks
        .ui
        .hints
        .as_ref()
        .map(|cache| cache.stamp)
        .unwrap();
    hints::ensure(&mut app, 1.0);
    assert_eq!(
        app.disks.ui.hints.as_ref().map(|cache| cache.stamp),
        Some(first)
    );
    app.inventory_at = Some(7);
    hints::ensure(&mut app, 1.5);
    assert_eq!(
        app.disks.ui.hints.as_ref().map(|cache| cache.stamp),
        Some(first + 1)
    );
}

#[test]
fn the_map_job_places_files_of_the_scan_and_its_easy_and_review_folders() {
    let tree = fake_tree(&Hints::default());
    let input = hints::roots_of(&tree, &d_id());
    assert_eq!(input.volume, d_id());
    let files = input
        .roots
        .iter()
        .filter(|(path, _, _)| path.to_string_lossy().ends_with(".sys"))
        .count();
    assert!(files >= 2, "pagefile and hiberfil are large files");
    let easy = input
        .roots
        .iter()
        .filter(|(_, class, _)| *class == SpaceClass::Easy)
        .count();
    let review = input
        .roots
        .iter()
        .filter(|(_, class, _)| *class == SpaceClass::Review)
        .count();
    assert!((1..=5).contains(&easy), "{easy}");
    assert!(review >= 1);
    assert!(input.roots.len() <= 150 + 5 + 2);
}

#[test]
fn without_a_scan_there_is_nothing_to_place() {
    let app = crate::app::for_tests();
    assert!(hints::sample_input(&app, &d_id()).is_none());
}

#[test]
fn small_text_helpers() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1_204), "1,204");
    assert_eq!(thousands(12_345_678), "12,345,678");
    // 2026-12-06 and 2026-12-10 12:00 UTC.
    assert_eq!(short_date(1_796_904_000_000 - 4 * 86_400_000), "6 Dec");
    assert_eq!(
        crate::disks::view_state::long_date(1_796_904_000_000),
        "10 Dec 2026"
    );
    assert_eq!(short_date(0), "1 Jan");
}

#[test]
fn roots_compare_without_case_or_trailing_separators() {
    use crate::disks::view_state::same_root;
    assert!(same_root(Path::new("C:\\"), Path::new("c:/")));
    assert!(same_root(Path::new("D:\\Data\\"), Path::new("d:\\data")));
    assert!(!same_root(Path::new("C:\\Users"), Path::new("C:\\")));
}
