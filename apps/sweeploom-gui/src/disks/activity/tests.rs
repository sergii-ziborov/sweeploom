//! Tests of Disks › Activity: the contract of M0 (the fake screen answers, nothing records) and the
//! wiring of focus, the Live ask and the volume points.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::app::{for_layout_tests, for_tests};

/// A fresh folder path under the system temp folder (not created).
pub(super) fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "sweeploom-d4-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn the_real_screen_starts_empty_and_the_fake_one_has_history_and_neither_records() {
    let real = Activity::new();
    assert!(real.series.is_empty() && !real.is_recording());
    let fake = Activity::for_tests();
    assert_eq!(fake.series.len(), 2);
    assert!(!fake.is_recording() && fake.inert);
    assert_eq!(fake.volumes.len(), 3, "C:, D: and E:");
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
    assert!(
        now.disks[0].temp_c.is_some(),
        "a reading within ten minutes"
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
    let week = disk_series(&app, None, 7 * 86_400);
    assert!(week.len() > 100, "a week of hour points: {}", week.len());
    assert!(disk_series(&app, Some("no such disk"), 60).is_empty());
    let c = volume_series(&app, Path::new("C:\\"), 30);
    assert!(c.len() > 600 && c.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(volume_series(&app, Path::new("Z:\\"), 30).is_empty());
}

#[test]
fn the_spark_of_a_disk_runs_oldest_first() {
    let app = for_tests();
    let now = now(&app);
    let spark = &now.disks[0].spark;
    assert_eq!(spark.len(), 60);
    let (_, newest) = app.disks.activity.series[0]
        .fast
        .iter()
        .next_back()
        .map(|p| (p.at, (p.read + p.write) as f32))
        .unwrap();
    assert!((spark.last().unwrap() - newest).abs() < 1.0);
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
    assert!(!app.disks.activity.fast_wanted());
    want_fast(&mut app, true);
    assert!(app.disks.activity.fast_wanted());
    want_fast(&mut app, false);
    assert!(!app.disks.activity.fast_wanted());
}

#[test]
fn focus_picks_the_disk_and_the_pane() {
    let mut app = for_tests();
    let key = app.disks.activity.series[1].key.clone();
    let id = DiskId {
        number: 1,
        unique: "not the key but the number matches".into(),
    };
    focus(&mut app, Some(&id), Some(Pane::Temperature));
    assert_eq!(app.disks.activity.ui.disk, Some(key));
    assert_eq!(app.disks.activity.ui.pane, Pane::Temperature);
    focus(&mut app, None, Some(Pane::Space));
    assert!(
        app.disks.activity.ui.disk.is_some(),
        "no disk given: unchanged"
    );
    assert_eq!(app.disks.activity.ui.tight, Tab::Pane(Pane::Space));
}

#[test]
fn the_tab_draws_and_a_spark_reserves_its_space_without_starting_anything() {
    let mut app = for_layout_tests();
    app.nav = Nav::Disks;
    app.disks.view = DisksView::Activity;
    let ctx = egui::Context::default();
    let id = app.disks.activity.series[0].key.clone();
    let id = DiskId {
        number: 0,
        unique: id,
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
    assert_eq!(app.gate.waiters(), 0, "no recorder is waiting on the gate");
}

#[test]
fn a_fresh_volume_list_makes_points_once_an_hour_and_at_once_on_a_jump() {
    let mut act = Activity::new();
    let c = |available: u64| vec![(PathBuf::from("C:\\"), 1_000_000_u64, available)];
    on_volumes(&mut act, &c(500_000), 1_000_000_000);
    on_volumes(&mut act, &c(499_000), 1_000_010_000);
    assert_eq!(act.volumes[0].ring.len(), 1, "the same hour, a 0.1 % move");
    on_volumes(&mut act, &c(480_000), 1_000_020_000);
    assert_eq!(
        act.volumes[0].ring.len(),
        2,
        "a 2 % move is recorded at once"
    );
    on_volumes(&mut act, &c(480_000), 1_000_020_000 + 3_601_000);
    assert_eq!(act.volumes[0].ring.len(), 3, "an hour later");
    on_volumes(&mut act, &[(PathBuf::from("X:\\"), 0, 0)], 1_000_030_000);
    assert_eq!(act.volumes.len(), 1, "a volume of size 0 is ignored");
}
