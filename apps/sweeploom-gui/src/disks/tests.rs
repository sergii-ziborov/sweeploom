//! Contract tests of the Disks screen (P0).

use super::*;
use crate::app::{for_layout_tests, for_tests};
use crate::top_tabs::{self, TabKey};

#[test]
fn the_tabs_are_the_four_views_of_the_spec_and_store_drops_two() {
    let mut app = for_tests();
    app.nav = Nav::Disks;
    let header = top_tabs::declare(&app);
    let labels: Vec<_> = header.tabs.iter().map(|tab| tab.label).collect();
    if crate::edition::STORE {
        assert_eq!(labels, ["Drives", "Activity", "Space map"]);
    } else {
        assert_eq!(
            labels,
            ["Drives", "Activity", "Space map", "Layout", "Health"]
        );
    }
    assert_eq!(header.selected, Some(TabKey::Disks(DisksView::Drives)));
    assert_eq!(
        header.tabs[0].badge.as_ref().map(|b| b.text.as_str()),
        Some("2")
    );
}

#[test]
fn picking_a_tab_round_trips() {
    let mut app = for_tests();
    app.nav = Nav::Disks;
    for tab in top_tabs::declare(&app).tabs {
        top_tabs::pick(&mut app, tab.key);
        assert_eq!(top_tabs::declare(&app).selected, Some(tab.key));
    }
}

#[test]
fn fake_data_is_ready_at_once_and_a_fake_run_changes_it() {
    let screen = DisksScreen::for_tests();
    let snapshot = screen.data.snapshot().expect("snapshot");
    assert_eq!(snapshot.disks.len(), 2);
    let health = screen.data.health(&snapshot.disks[0].id).expect("health");
    assert_eq!(health.temperature_c, Some(41));
    let d = &snapshot.disks[1].partitions[1];
    let volume = d.volume.as_ref().expect("D:").id.clone();
    let map = screen.data.map(&volume).expect("a map of D:");
    assert_eq!(map.files.len(), 60);
    assert!(screen.data.error().is_none() && screen.data.job().is_none());
}

#[test]
fn analysis_is_kept_only_while_the_layout_is_the_same() {
    let mut screen = DisksScreen::for_tests();
    let disk = screen.data.snapshot().unwrap().disks[0].clone();
    assert!(screen.data.analysis(&disk.id).is_none());
    let current = sweeploom_disks::fingerprint::of_disk(&disk);
    let analysis = sweeploom_disks::fake_data::analysis(&disk, &current);
    screen.data.store_analysis(analysis);
    assert!(screen.data.analysis(&disk.id).is_some());
    let stale = sweeploom_disks::fake_data::analysis(&disk, "not-the-layout");
    screen.data.store_analysis(stale);
    assert!(screen.data.analysis(&disk.id).is_none());
}

#[test]
fn admin_analysis_restores_usb_nvme_health_and_survives_a_plain_refresh() {
    let mut screen = DisksScreen::for_tests();
    let disk = screen.data.snapshot().unwrap().disks[0].clone();
    let current = sweeploom_disks::fingerprint::of_disk(&disk);
    let expected = screen.data.health(&disk.id).unwrap().nvme.clone().unwrap();
    {
        let health = screen.data.health.get_mut(&disk.id).unwrap();
        health.nvme = None;
        health.temperature_c = None;
        health.status = sweeploom_disks::HealthStatus::Unknown;
    }
    let mut analysis = sweeploom_disks::fake_data::analysis(&disk, &current);
    analysis.nvme = Some(expected.clone());
    screen.data.store_analysis(analysis);
    let restored = screen.data.health(&disk.id).unwrap();
    assert_eq!(restored.nvme.as_ref(), Some(&expected));
    assert_eq!(restored.temperature_c, Some(41));
    assert_eq!(restored.status, sweeploom_disks::HealthStatus::Healthy);

    let mut plain = restored.clone();
    plain.nvme = None;
    plain.temperature_c = None;
    plain.status = sweeploom_disks::HealthStatus::Unknown;
    screen.data.store_health(plain);
    let after_refresh = screen.data.health(&disk.id).unwrap();
    assert_eq!(after_refresh.nvme.as_ref(), Some(&expected));
    assert_eq!(after_refresh.temperature_c, Some(41));
}

#[test]
fn drawing_every_tab_in_a_layout_app_starts_nothing() {
    let mut app = for_layout_tests();
    app.nav = Nav::Disks;
    let ctx = egui::Context::default();
    for view in [
        DisksView::Drives,
        DisksView::Activity,
        DisksView::SpaceMap,
        DisksView::Layout,
        DisksView::Health,
    ] {
        app.disks.view = view;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| super::ui(&mut app, ui));
        });
    }
    assert!(app.disks.data.job().is_none());
    assert!(!ops::busy(&app) && !dialog_open(&app));
    assert!(app.disks.selection.is_none());
}

#[test]
fn the_screen_fits_a_new_app_without_touching_disks() {
    let screen = DisksScreen::new();
    // Nothing is read until the screen opens.
    assert!(screen.data.snapshot().is_none());
    assert!(screen.data.job().is_none());
}

#[test]
fn selections_name_their_disk() {
    let disk = DiskId {
        number: 1,
        unique: "u".to_owned(),
    };
    let extent = Extent::new(1, 2);
    assert_eq!(Selection::Disk(disk.clone()).disk(), &disk);
    assert_eq!(
        Selection::Partition {
            disk: disk.clone(),
            extent
        }
        .disk(),
        &disk
    );
    assert_eq!(
        Selection::Free {
            disk: disk.clone(),
            extent
        }
        .disk(),
        &disk
    );
}
