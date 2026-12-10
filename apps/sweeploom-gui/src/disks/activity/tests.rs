//! Contract tests of Disks › Activity (M0).

use super::*;
use crate::app::{for_layout_tests, for_tests};

#[test]
fn the_real_screen_starts_empty_and_the_fake_one_has_history_and_neither_records() {
    let real = Activity::new();
    assert!(real.history.is_empty() && !real.is_recording());
    let fake = Activity::for_tests();
    assert_eq!(fake.history.len(), 2);
    assert!(!fake.is_recording());
}

#[test]
fn now_and_the_series_answer_from_the_fake_history() {
    let app = for_tests();
    let now = now(&app);
    assert_eq!(now.disks.len(), 2);
    assert!(
        !now.stale
            && now
                .disks
                .iter()
                .all(|d| d.busy_pct.is_some() && d.resp_ms.is_some() && d.spark.len() == 60)
    );
    assert!(
        now.disks[0].label.contains("Samsung"),
        "the label comes from the disk snapshot"
    );
    let one = disk_series(&app, Some(&now.disks[0].key), 60);
    let all = disk_series(&app, None, 60);
    assert!(one.len() >= 59 && one.len() == all.len());
    assert!(
        all.iter().zip(&one).all(|(a, b)| a.1 >= b.1),
        "all disks add up"
    );
    let day = disk_series(&app, Some(&now.disks[1].key), 86_400);
    assert!(day.len() > 1_000, "a day of minute points: {}", day.len());
    assert!(disk_series(&app, Some("no such disk"), 60).is_empty());
    assert!(volume_series(&app, Path::new("C:\\"), 30).is_empty());
}

#[test]
fn live_means_the_activity_tab_is_on_screen_and_the_modal_can_ask_for_fast_reads() {
    let mut app = for_tests();
    assert!(!wants_live(&app));
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Drives;
    assert!(!wants_live(&app));
    app.disks.view = DisksView::Activity;
    assert!(wants_live(&app) && available(&app));
    want_fast(&mut app, true);
    assert!(app.disks.activity.fast);
    let id = DiskId {
        number: 0,
        unique: "u".into(),
    };
    focus(&mut app, Some(&id), Some(Pane::Temperature));
    assert_eq!(
        app.disks.activity.focus,
        Some((Some(id), Some(Pane::Temperature)))
    );
}

#[test]
fn the_tab_draws_and_a_spark_reserves_its_space_without_starting_anything() {
    let mut app = for_layout_tests();
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Activity;
    let ctx = egui::Context::default();
    let id = DiskId {
        number: 0,
        unique: "u".into(),
    };
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |panel| {
            ui(&mut app, panel);
            let rect = egui::Rect::from_min_size(panel.cursor().min, egui::vec2(64.0, 18.0));
            let response = spark(panel, rect, &app, &id);
            assert_eq!(response.rect.size(), egui::vec2(64.0, 18.0));
        });
    });
    assert!(!app.disks.activity.is_recording());
    on_volumes(&mut app.disks.activity, &[(PathBuf::from("C:\\"), 1, 2)], 5);
}
