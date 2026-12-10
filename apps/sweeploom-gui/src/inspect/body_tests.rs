//! The Inspector body fits its modal at every window size (spec S.8, F.2): the
//! process and session Overview and the Disk tab never overflow and never need
//! the scroll fallback at scale 1.0, and the smallest window gets the smallest
//! tier.

use std::time::Instant;

use eframe::egui::{self, Pos2, Rect, Vec2, vec2};

use crate::app::SweepLoomApp;
use crate::inspect::disk_job::DiskEntry;
use crate::inspect::tests::app_with;
use crate::inspect::{InspectTab, Subject, fixtures};
use crate::widgets::fit::{self, PageFit, Tier};

/// Windows to try: the smallest, common sizes and a tall one.
const WINDOWS: [(f32, f32); 6] = [
    (880.0, 600.0),
    (880.0, 700.0),
    (1280.0, 800.0),
    (1360.0, 860.0),
    (1100.0, 1000.0),
    (1500.0, 1100.0),
];

fn measure(app: &mut SweepLoomApp, window: Vec2) -> PageFit {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::inspect::show(ctx, app));
    }
    fit::last_fixed(&ctx).unwrap_or_default()
}

fn each_window(mut app: SweepLoomApp, tab: &str) {
    for (w, h) in WINDOWS {
        let fit = measure(&mut app, vec2(w, h));
        let at = format!("{tab} at {w}x{h}: {fit:?}");
        assert!(fit.overflow <= 1.0, "{at}");
        assert!(!fit.fallback, "{at}");
        if (w, h) == (880.0, 600.0) {
            assert_eq!(fit.tier, Tier::Tight, "{at}");
        }
    }
}

#[test]
fn the_process_overview_fits_every_window() {
    let process = fixtures::process(7, "node");
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    each_window(app, "process overview");
}

#[test]
fn the_session_overview_fits_every_window() {
    let members: Vec<_> = (1..=12).map(|pid| fixtures::process(pid, "node")).collect();
    let refs: Vec<_> = members.iter().collect();
    let session = fixtures::session(1, &refs);
    let id = session.id;
    let mut app = app_with(members.clone(), vec![session]);
    app.inspect
        .open(Subject::Session(id), InspectTab::Overview, None);
    each_window(app, "session overview");
}

#[test]
fn the_disk_tab_fits_every_window_and_its_list_scrolls_inside() {
    let process = fixtures::process(7, "node");
    let key = process.key;
    let mut app = app_with(vec![process], Vec::new());
    app.inspect.disk.inject(
        key,
        DiskEntry {
            listing: fixtures::listing(),
            at: Instant::now(),
        },
    );
    app.inspect
        .open(Subject::Process(key), InspectTab::Disk, None);
    each_window(app, "disk tab");
}
