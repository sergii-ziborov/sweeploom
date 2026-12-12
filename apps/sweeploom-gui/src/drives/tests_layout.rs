//! Headless renders of Vault › Drive Sync: every state fits the page with no overflow and says the
//! right sentence.

use eframe::egui::{self, Pos2, Rect, Shape, Vec2, vec2};

use super::fake::Scene;
use super::ui_modal::OVER_ID;
use super::{Note, RowState};
use crate::app::{SweepLoomApp, for_layout_tests};
use crate::widgets::fit::{self, PageFit};

fn collect(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        _ => {}
    }
}

fn texts(output: &egui::FullOutput) -> String {
    let mut out = String::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

pub(super) struct Shot {
    pub text: String,
    pub fit: PageFit,
    pub modal_over: f32,
}

pub(super) fn render(
    app: &mut SweepLoomApp,
    size: Vec2,
    mut add: impl FnMut(&mut SweepLoomApp, &mut egui::Ui),
) -> Shot {
    let ctx = egui::Context::default();
    let mut text = String::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| fit::page(ui, |ui| add(app, ui)));
        });
        text = texts(&output);
    }
    Shot {
        text,
        fit: fit::last(&ctx).expect("a page was drawn"),
        modal_over: ctx.data(|data| data.get_temp::<f32>(egui::Id::new(OVER_ID)).unwrap_or(0.0)),
    }
}

pub(super) fn tab(scene: Scene, select: usize, size: Vec2) -> Shot {
    let mut app = for_layout_tests();
    app.drives.inject_shot_fake(scene);
    app.drives.select_fake(select);
    render(&mut app, size, super::ui)
}

pub(super) const MIN: Vec2 = vec2(620.0, 512.0);
pub(super) const WIDE: Vec2 = vec2(1114.0, 770.0);

#[test]
fn every_drive_fits_the_smallest_page_with_no_overflow_and_a_real_jobs_list() {
    for scene in [Scene::Running, Scene::Review] {
        for select in 0..3 {
            for size in [MIN, WIDE] {
                let shot = tab(scene, select, size);
                assert!(
                    shot.fit.overflow <= 0.5,
                    "{scene:?} {select} {size:?}: {}",
                    shot.fit.overflow
                );
                if select == 0 {
                    assert!(
                        shot.fit.trailing && shot.fit.trailing_height >= 160.0,
                        "{:?}",
                        shot.fit
                    );
                }
            }
        }
    }
}

#[test]
fn the_running_drive_shows_its_folders_progress_and_buttons() {
    let text = tab(Scene::Running, 0, MIN).text;
    for expect in [
        "Backup-64",
        "Connected \u{b7} syncing 42%",
        "BACKUP-64 \u{b7} exFAT",
        "FOLDERS",
        "+ Add folder",
        "Work",
        "Pictures",
        "Mirror",
        "encrypted vault file",
        "Last run 2 h ago \u{b7} 1,204 files",
        "42%",
        "IMG_2231.CR3",
        "Sync now",
        "Preview",
        "Stop",
        "+ Add drive",
        "Sync all now",
    ] {
        assert!(text.contains(expect), "missing {expect:?} in:\n{text}");
    }
    assert!(text.contains("E:") && text.contains("KEY") && text.contains("Archive-2TB"));
    assert!(text.contains("/s"), "the rate shows while running:\n{text}");
}

#[test]
fn a_key_drive_offers_the_lock_toggles_on_windows_only() {
    let text = tab(Scene::Running, 1, MIN).text;
    assert!(text.contains("Sync automatically when connected"));
    assert!(text.contains("No folders yet"));
    if cfg!(windows) {
        assert!(
            text.contains("Lock this PC when this drive is removed"),
            "{text}"
        );
        assert!(text.contains("Also lock the vault"));
    } else {
        assert!(!text.contains("Lock this PC"));
    }
}

#[test]
fn the_review_scene_puts_the_reason_in_the_slot_in_place_of_the_last_run() {
    let text = tab(Scene::Review, 0, MIN).text;
    assert!(
        text.contains("Review needed: 412 files would be deleted (38%)."),
        "{text}"
    );
    assert!(text.contains("Preview\u{2026}"));
    assert!(
        !text.contains("Last run"),
        "the slot takes the last-run row"
    );
    let key = tab(Scene::Review, 1, MIN).text;
    assert!(
        key.contains("Waiting for you to sign in to Windows."),
        "{key}"
    );
    assert!(key.contains("Connected \u{b7} queued"));
}

#[test]
fn an_absent_drive_shows_its_last_report_and_cannot_sync() {
    let text = tab(Scene::Running, 2, MIN).text;
    assert!(text.contains("Not connected"));
    assert!(text.contains("2 errors"), "{text}");
    assert!(text.contains("Report"));
}

#[test]
fn every_status_slot_fits_the_page() {
    type Tweak = fn(&mut Note);
    let cases: [(RowState, Tweak); 4] = [
        (RowState::Locked, |_| {}),
        (RowState::Settling, |_| {}),
        (RowState::Idle { last: None }, |n| n.unverified = true),
        (RowState::Failed, |n| {
            n.failed = Some("The drive could not be read or written.".into())
        }),
    ];
    for (state, tweak) in cases {
        let mut app = for_layout_tests();
        app.drives.inject_shot_fake(Scene::Running);
        if let Some(rows) = app.drives.fake.as_mut() {
            rows[0].state = state.clone();
        }
        app.drives.notes.clear();
        tweak(app.drives.notes.entry("d-backup".into()).or_default());
        let shot = render(&mut app, MIN, super::ui);
        assert!(shot.fit.overflow <= 0.5, "{state:?}: {}", shot.fit.overflow);
        assert!(
            shot.fit.trailing_height >= 160.0,
            "{state:?}: {}",
            shot.fit.trailing_height
        );
    }
}

#[test]
fn the_empty_page_and_the_damaged_note_fit() {
    let mut app = for_layout_tests();
    let shot = render(&mut app, MIN, super::ui);
    assert!(shot.fit.overflow <= 0.5);
    assert!(
        shot.text
            .contains("Connect a USB drive, then choose Add drive."),
        "{}",
        shot.text
    );
    app.drives.damaged = true;
    let shot = render(&mut app, MIN, super::ui);
    assert!(
        shot.text.contains("Drive settings were damaged and reset."),
        "{}",
        shot.text
    );
    assert!(shot.text.contains("Show file"));
}
