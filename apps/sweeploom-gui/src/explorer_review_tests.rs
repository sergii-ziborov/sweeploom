//! What the Explorer's Clean generated, Safety column and reclaimable bytes do with the
//! selection, the review rows and the saved scan.

use std::path::{Path, PathBuf};

use eframe::egui;
use sweeploom_dev::ReviewRow;

use crate::app::{SweepLoomApp, for_tests};
use crate::native_cleanup::Filter;
use crate::nav::Nav;
use crate::screens::explorer_actions_outermost as outermost;

fn restored() -> SweepLoomApp {
    let mut app = for_tests();
    app.inventory = sweeploom_disks::fake_tree::report('C');
    app.inventory_at = Some(crate::scan_history::now_ms());
    app.inventory_cached = true;
    app.nav = Nav::Cleanup;
    app.ensure_index();
    app
}

fn frame(app: &mut SweepLoomApp) {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1300.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| crate::native_cleanup::ui(app, ui));
    });
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// A review row for a folder of the fake scan, with its size from the scan.
fn row(app: &SweepLoomApp, text: &str) -> ReviewRow {
    let node = app
        .inventory
        .as_ref()
        .unwrap()
        .node(Path::new(text))
        .unwrap();
    ReviewRow {
        candidate: crate::native_cleanup::scanned_cache_candidate(node, 1).unwrap(),
        selected: false,
        title: text.to_owned(),
    }
}

const DOCUMENTS: &str = "C:\\Users\\me\\Documents";
const TARGET: &str = "C:\\Users\\me\\Documents\\src\\sweeploom\\target";
const PROJECT: &str = "C:\\Users\\me\\Documents\\src\\sweeploom";

#[test]
fn a_row_ticked_under_one_chip_is_not_acted_on_from_another() {
    let mut app = restored();
    app.selected_explorer.insert(path(DOCUMENTS));
    frame(&mut app);
    assert_eq!(outermost(&app.selected_explorer), [path(DOCUMENTS)]);
    // The user switches to Build output and ticks one `target` row.
    app.pick_filter(Filter::BuildOutput);
    frame(&mut app);
    assert!(
        app.selected_explorer.is_empty(),
        "the folder ticked under All is gone"
    );
    app.selected_explorer.insert(path(TARGET));
    frame(&mut app);
    assert_eq!(
        outermost(&app.selected_explorer),
        [path(TARGET)],
        "what the bar acts on is only what the table shows"
    );
    // Picking the same chip again keeps the selection; another chip drops it.
    app.pick_filter(Filter::BuildOutput);
    frame(&mut app);
    assert_eq!(app.selected_explorer.len(), 1);
    app.native_cleanup.show_projects();
    frame(&mut app);
    assert!(app.selected_explorer.is_empty());
}

#[test]
fn a_clean_click_over_many_projects_asks_before_it_walks_them() {
    let mut app = restored();
    let report = app.inventory.as_mut().unwrap();
    report.projects = (0..40)
        .map(|index| path(&format!("C:\\Users\\me\\Documents\\p{index:02}")))
        .collect();
    let root = path("C:\\Users\\me");
    app.clean_selection(std::slice::from_ref(&root));
    let (paths, count) = app.native_cleanup.broad_check().expect("it asks first");
    assert_eq!((paths, count), (&[root][..], 40));
    assert!(app.rebuild_rx.is_none(), "nothing was read yet");
    app.native_cleanup.decline_broad();
    assert!(app.native_cleanup.broad_check().is_none());
    assert!(app.rebuild_rx.is_none());
}

#[test]
fn every_clean_click_checks_its_projects_again() {
    let mut app = restored();
    let selection = [path(DOCUMENTS)];
    assert_eq!(app.projects_to_check(&selection), [path(PROJECT)]);
    app.review.push(row(&app, TARGET));
    assert_eq!(
        app.projects_to_check(&selection),
        [path(PROJECT)],
        "a project that already has a verdict is checked again"
    );
}

#[test]
fn a_new_scan_drops_the_verdicts_made_against_the_old_one() {
    let mut app = restored();
    app.review.push(row(&app, TARGET));
    let (tx, rx) = crossbeam_channel::unbounded();
    let report = sweeploom_disks::fake_tree::report('C').unwrap();
    tx.send(crate::scan_job::ScanMsg::Tree(report)).unwrap();
    tx.send(crate::scan_job::ScanMsg::Finished(Ok(()))).unwrap();
    app.scan_rx = Some(rx);
    app.scanning = true;
    let _ = app.poll_disk(false);
    assert!(app.review.is_empty(), "Safety would be stale");
}

#[test]
fn the_safety_column_waits_for_a_verdict() {
    let mut app = restored();
    let lines = crate::screens::explorer_lines_for_tests(&app, Filter::BuildOutput).rows;
    assert!(!lines.is_empty());
    assert!(!crate::screens::explorer_any_checked(&app, &lines));
    app.review.push(row(&app, TARGET));
    assert!(crate::screens::explorer_any_checked(&app, &lines));
}

#[test]
fn reclaimable_bytes_keep_the_projects_nobody_checked() {
    // Two projects on D:, one folder of build output each.
    let mut app = restored();
    app.inventory = sweeploom_disks::fake_tree::report('D');
    app.ensure_index();
    let scan = app.native_cleanup.index().unwrap().totals[&Filter::BuildOutput].0;
    assert!(scan > 0);
    assert_eq!(crate::screens::review_bytes(&app), Some((scan, false)));
    // One project is checked: the tile must not drop to that project's bytes.
    let checked = row(&app, "D:\\Projects\\sweeploom\\target");
    let checked_bytes = checked.candidate.allocated_bytes.unwrap();
    app.review.push(checked);
    let (bytes, complete) = crate::screens::review_bytes(&app).unwrap();
    assert!(bytes >= scan - checked_bytes, "{bytes} vs {scan}");
    assert!(
        !complete,
        "the rest of the scan is a lower bound, never exact"
    );
}

#[test]
fn caches_the_scan_measured_are_offered_to_clean_generated() {
    let app = restored();
    let index = app.native_cleanup.index().unwrap();
    let caches = index
        .matches
        .get(&Filter::Caches)
        .cloned()
        .unwrap_or_default();
    let packages = index
        .matches
        .get(&Filter::Packages)
        .cloned()
        .unwrap_or_default();
    let Some(item) = caches.first().or(packages.first()) else {
        return; // the fake tree has no cache folder: nothing to offer
    };
    let selection = [item.path.clone()];
    assert!(app.clean_possible(&selection));
    let offered = app.cache_candidates_for(&selection, &[]);
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].path, item.path);
}
