//! Headless renders of the dialogs and of Settings › Drive Sync, and the wording sweep.

use eframe::egui::{self, Pos2, Rect, vec2};

use super::fake::{Scene, ShotDialog};
use super::tests_layout::{MIN, WIDE, render, tab};
use super::{DriveId, Drives, dialog_open};
use crate::app::for_layout_tests;
use crate::widgets::fit::{self};

#[test]
fn the_dialogs_fit_a_window_of_880_by_600() {
    let want = [
        (
            ShotDialog::Editor,
            vec![
                "Add folder",
                "Source",
                "Folder name on the drive",
                super::ui_editor::VAULT_NOTE,
                "I understand",
                "Save",
                "Cancel",
            ],
        ),
        (
            ShotDialog::Preview,
            vec![
                "Preview",
                "Run anyway",
                "Review needed: 412 files would be deleted (38%).",
                "Copy 1,204",
            ],
        ),
        (
            ShotDialog::Report,
            vec!["Report", "Archive", "Done with 2 errors", "scan-0412.tif"],
        ),
        (
            ShotDialog::Add,
            vec![
                "Add a drive",
                "hidden .sweeploom-sync folder",
                "Use only as a key",
            ],
        ),
    ];
    for (which, expect) in want {
        let mut app = for_layout_tests();
        app.drives.inject_shot_fake(Scene::Running);
        app.drives.show_shot_dialog(which);
        assert!(dialog_open(&app));
        let shot = render(&mut app, vec2(880.0, 600.0), super::ui);
        assert!(
            shot.modal_over <= 0.5,
            "{which:?} runs {} past its area",
            shot.modal_over
        );
        for text in expect {
            assert!(
                shot.text.contains(text),
                "{which:?}: missing {text:?} in:\n{}",
                shot.text
            );
        }
    }
}

#[test]
fn a_modal_never_outgrows_a_small_window() {
    let ctx = egui::Context::default();
    let size = vec2(620.0, 512.0);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        let fitted = super::ui_modal::fit(ctx, vec2(760.0, 520.0));
        assert!(
            fitted.x <= size.x - 16.0 && fitted.y <= size.y - 16.0,
            "{fitted:?}"
        );
    });
}

#[test]
fn closing_a_dialog_ends_it() {
    let mut app = for_layout_tests();
    assert!(!dialog_open(&app));
    app.drives.inject_shot_fake(Scene::Running);
    app.drives.show_shot_dialog(ShotDialog::Report);
    assert!(dialog_open(&app));
    app.drives.close_dialogs();
    assert!(!dialog_open(&app));
}

#[test]
fn settings_fit_at_the_smallest_page_and_list_the_drives() {
    let mut app = for_layout_tests();
    app.drives.inject_shot_fake(Scene::Running);
    app.prefs.vault.lock_test_mode = true;
    for size in [MIN, WIDE] {
        let shot = render(&mut app, size, |app, ui| {
            let tier = fit::page_tier(ui.ctx());
            super::settings(app, ui, tier);
        });
        assert!(shot.fit.overflow <= 0.5, "{size:?}: {}", shot.fit.overflow);
        for expect in [
            "Syncing",
            "Start Drive Sync when a configured drive is connected",
            "Low-priority disk I/O",
            "Keep archived versions for",
            "30 days",
        ] {
            assert!(
                shot.text.contains(expect),
                "missing {expect:?} in:\n{}",
                shot.text
            );
        }
        if cfg!(windows) {
            for expect in [
                "Key drives",
                "Allow key drives to lock this PC",
                "Test mode",
                "Safely Remove",
                "KEY",
                "Armed",
                "Simulate",
                "Manage in Vault",
            ] {
                assert!(
                    shot.text.contains(expect),
                    "missing {expect:?} in:\n{}",
                    shot.text
                );
            }
        }
    }
}

#[test]
fn simulating_a_removal_answers_in_a_sentence_and_locks_nothing() {
    let mut drives = Drives::inert();
    drives.inject_shot_fake(Scene::Running);
    let key = DriveId("d-key".into());
    let backup = DriveId("d-backup".into());
    let sim = |id, master| super::settings::simulation(&drives, id, master);
    assert_eq!(
        sim(&key, true),
        "Simulation: this PC would lock (signal: drive removal)."
    );
    assert_eq!(
        sim(&backup, true),
        "Simulation: no lock \u{2014} this drive is not armed."
    );
    assert!(sim(&key, false).contains("switched off"));
    assert_eq!(super::settings::days_text(365), "1 year");
    assert_eq!(super::settings::days_text(90), "90 days");
}

#[test]
fn no_screen_names_another_operating_system() {
    let mut all = String::new();
    for scene in [Scene::Running, Scene::Review] {
        for select in 0..3 {
            all.push_str(&tab(scene, select, MIN).text);
        }
    }
    for which in [
        ShotDialog::Editor,
        ShotDialog::Preview,
        ShotDialog::Report,
        ShotDialog::Add,
    ] {
        let mut app = for_layout_tests();
        app.drives.inject_shot_fake(Scene::Running);
        app.drives.show_shot_dialog(which);
        all.push_str(&render(&mut app, vec2(880.0, 600.0), super::ui).text);
    }
    let mut app = for_layout_tests();
    app.drives.inject_shot_fake(Scene::Running);
    all.push_str(
        &render(&mut app, MIN, |app, ui| {
            super::settings(app, ui, fit::Tier::Roomy)
        })
        .text,
    );
    if cfg!(windows) {
        for other in ["Finder", "this Mac", "macOS", "Trash"] {
            assert!(!all.contains(other), "{other:?} on a Windows build");
        }
    }
}
