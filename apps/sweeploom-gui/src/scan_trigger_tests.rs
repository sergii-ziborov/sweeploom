//! Nothing walks the disk or reads a tool on its own: every job starts from a user action.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

use crate::app::{SweepLoomApp, for_tests};
use crate::nav::Nav;

/// An app that restored a saved scan, as the real one does at launch.
fn restored() -> SweepLoomApp {
    let mut app = for_tests();
    app.inventory = sweeploom_disks::fake_tree::report('C');
    app.inventory_at = Some(crate::scan_history::now_ms());
    app.inventory_cached = true;
    app.nav = Nav::Cleanup;
    app
}

/// Draw the Cleanup page for `frames` frames, the way the window does.
fn draw(app: &mut SweepLoomApp, frames: usize) {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for _ in 0..frames {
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
}

/// No job of any kind is running.
fn assert_idle(app: &SweepLoomApp) {
    assert!(app.scan_rx.is_none(), "a walk started");
    assert!(app.rebuild_rx.is_none(), "a review started");
    assert!(app.ai_rx.is_none(), "an AI listing started");
    assert!(app.apply_rx.is_none(), "a cleanup started");
    assert!(app.native_cleanup.idle(), "a tool listing started");
    assert!(app.project_sizes.is_idle(), "a size measurement started");
}

#[test]
fn a_restored_scan_drawn_for_a_few_frames_starts_no_job() {
    let mut app = restored();
    draw(&mut app, 3);
    assert_idle(&app);
}

#[test]
fn moving_to_the_recycle_bin_removes_the_node_and_starts_no_walk() {
    let mut app = restored();
    let root = app.inventory.as_ref().unwrap().root.clone();
    let victim = app.inventory.as_ref().unwrap().tree.children[0]
        .path
        .clone();
    let before = app.inventory.as_ref().unwrap().tree.children.len();
    app.disk_actions
        .finish_trash_for_tests(vec![victim.clone()], Vec::new());
    app.poll_trash();
    let report = app.inventory.as_ref().unwrap();
    assert_eq!(report.root, root);
    assert_eq!(report.tree.children.len(), before - 1);
    assert!(report.node(&victim).is_none());
    assert_idle(&app);
}

#[test]
fn a_finished_scan_with_new_projects_starts_no_review() {
    let mut app = for_tests();
    let mut report = sweeploom_disks::fake_tree::report('D').unwrap();
    report.projects.push(PathBuf::from("D:\\Projects\\fresh"));
    let tree = report;
    let (tx, rx) = crossbeam_channel::unbounded();
    tx.send(crate::scan_job::ScanMsg::Tree(tree)).unwrap();
    tx.send(crate::scan_job::ScanMsg::Finished(Ok(()))).unwrap();
    app.scan_rx = Some(rx);
    app.scanning = true;
    let _ = app.poll_disk(false);
    assert!(app.inventory.is_some() && app.scan_rx.is_none() && !app.scanning);
    assert!(app.rebuild_rx.is_none(), "a finished walk starts no review");
}

#[test]
fn a_stopped_scan_keeps_the_saved_scan_and_records_no_history() {
    let mut app = restored();
    let at = app.inventory_at;
    let saved = app.scan_history.scans().len();
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = crossbeam_channel::unbounded();
    app.scan_rx = Some(rx);
    app.scan_stop = Some(Arc::clone(&stop));
    app.scanning = true;
    app.stop_scan();
    assert!(stop.load(Ordering::Relaxed), "Stop raises the flag");
    tx.send(crate::scan_job::ScanMsg::Finished(Err(
        crate::scan_job::STOPPED.to_owned(),
    )))
    .unwrap();
    let _ = app.poll_disk(false);
    assert!(app.scan_rx.is_none() && app.scan_stop.is_none() && !app.scanning);
    assert_eq!(app.inventory_at, at);
    assert!(app.inventory.is_some(), "the last scan stays on screen");
    assert!(app.inventory_error.is_none());
    assert_eq!(app.scan_history.scans().len(), saved);
    assert!(
        app.action_message
            .as_deref()
            .is_some_and(|text| text.starts_with("Scan stopped. Showing the saved scan from"))
    );
}

#[test]
fn a_real_stopped_walk_sends_no_tree_and_no_history() {
    let root = std::env::temp_dir().join(format!("sweeploom-stop-{}", std::process::id()));
    std::fs::create_dir_all(root.join("a")).unwrap();
    std::fs::write(root.join("a").join("f"), b"x").unwrap();
    let stop = Arc::new(AtomicBool::new(true));
    let rx = crate::scan_job::spawn(root.clone(), stop);
    let mut finished = None;
    while let Ok(message) = rx.recv_timeout(std::time::Duration::from_secs(10)) {
        match message {
            crate::scan_job::ScanMsg::Tree(_) | crate::scan_job::ScanMsg::History(_) => {
                panic!("a stopped walk reports nothing")
            }
            crate::scan_job::ScanMsg::Finished(result) => {
                finished = Some(result);
                break;
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_dir_all(root);
    assert_eq!(finished, Some(Err(crate::scan_job::STOPPED.to_owned())));
}

#[test]
fn every_filter_chip_of_a_restored_scan_draws_without_starting_anything() {
    use crate::native_cleanup::{Filter, Pane};
    let mut app = restored();
    for filter in Filter::chips()
        .into_iter()
        .filter(|filter| !matches!(filter, Filter::Tool(_)))
    {
        app.native_cleanup.set_filter(filter);
        draw(&mut app, 3);
        assert_idle(&app);
    }
    // A tool chip's table is drawn too, but its CLI is read only when the chip is picked.
    app.native_cleanup.set_filter(Filter::Tool(Pane::Docker));
    draw(&mut app, 3);
    assert_idle(&app);
}

#[test]
fn a_tool_chip_reads_its_own_tool_once_when_picked_and_never_again_by_itself() {
    use crate::native_cleanup::{Filter, Pane};
    let mut app = restored();
    app.pick_filter(Filter::Tool(Pane::Docker));
    assert_eq!(
        app.native_cleanup.reads(Pane::Docker),
        1,
        "docker is read once"
    );
    for other in [
        Pane::Ios,
        Pane::Caches,
        Pane::Apps,
        Pane::Models,
        Pane::Data,
    ] {
        assert_eq!(app.native_cleanup.reads(other), 0, "{other:?}");
    }
    app.pick_filter(Filter::All);
    app.pick_filter(Filter::Tool(Pane::Docker));
    draw(&mut app, 3);
    assert_eq!(
        app.native_cleanup.reads(Pane::Docker),
        1,
        "a second pick starts no second read"
    );
}

#[test]
fn ollama_is_listed_by_its_button_only() {
    use crate::native_cleanup::{Filter, Pane};
    let mut app = restored();
    app.pick_filter(Filter::AiModels);
    draw(&mut app, 3);
    assert_eq!(app.native_cleanup.reads(Pane::Models), 0);
    app.list_models();
    assert_eq!(app.native_cleanup.reads(Pane::Models), 1);
}

#[test]
fn a_double_click_opens_a_folder_and_starts_no_walk() {
    let mut app = restored();
    let rows =
        crate::screens::explorer_lines_for_tests(&app, crate::native_cleanup::Filter::All).rows;
    let folder = rows
        .iter()
        .find(|line| line.has_children)
        .expect("a folder with rows");
    let key = crate::screens::toggle_for(folder, false, true).expect("a double click toggles");
    assert!(crate::screens::toggle_for(folder, false, false).is_none());
    let leaf = rows.iter().find(|line| !line.has_children).expect("a leaf");
    assert!(crate::screens::toggle_for(leaf, false, true).is_none());
    crate::screens::apply_toggle(&mut app, key.clone());
    assert!(app.expanded_explorer.contains(&key));
    crate::screens::apply_toggle(&mut app, key.clone());
    assert!(!app.expanded_explorer.contains(&key));
    assert_idle(&app);
}

#[test]
fn the_list_uses_the_same_current_folder_as_the_map() {
    let mut app = restored();
    let current = PathBuf::from("C:\\Users\\me\\Documents\\src");
    app.explorer_folder = Some(current.clone());

    let rows = crate::screens::explorer_lines_for_tests(&app, crate::native_cleanup::Filter::All);
    let names: Vec<_> = rows.rows.iter().map(|line| line.name.as_str()).collect();
    assert_eq!(names, ["sweeploom", "webapp"]);
    assert!(rows.rows.iter().all(|line| line.depth == 0));
    assert!(rows.rows.iter().all(|line| line.path.starts_with(&current)));

    app.explorer_folder = None;
    let root_rows =
        crate::screens::explorer_lines_for_tests(&app, crate::native_cleanup::Filter::All);
    assert!(root_rows.rows.iter().any(|line| line.name == "Users"));
}

#[path = "scan_frame_tests.rs"]
mod frame_tests;
