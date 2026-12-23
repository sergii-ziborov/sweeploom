use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

use super::{assert_idle, restored};
use crate::app::SweepLoomApp;
use crate::nav::Nav;

/// Whole frames of the window, the way `update()` runs them: header, page, dialogs and every
/// job poll. Nothing in a frame may start a job.
fn run_frames(app: &mut SweepLoomApp, ctx: &egui::Context, frames: usize, start: f64) {
    for index in 0..frames {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1300.0, 800.0),
            )),
            time: Some(start + index as f64 * 0.05),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| app.run_frame(ctx));
    }
}

#[test]
fn whole_frames_of_every_page_start_no_job() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for nav in [
        Nav::Cleanup,
        Nav::Overview,
        Nav::Disks,
        Nav::History,
        Nav::Ai,
    ] {
        let mut app = restored();
        app.nav = nav;
        run_frames(&mut app, &ctx, 6, 0.0);
        assert_idle(&app);
        assert!(app.inventory.is_some(), "{nav:?} keeps the saved scan");
    }
}

#[test]
fn a_real_double_click_on_a_folder_name_opens_it_and_starts_no_walk() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let mut app = restored();
    run_frames(&mut app, &ctx, 3, 0.0);
    let path: PathBuf = ctx
        .data(|data| data.get_temp(egui::Id::new("test-folder-name")))
        .expect("a folder row was drawn");
    let name_at = |ctx: &egui::Context| -> egui::Pos2 {
        let rect: egui::Rect = ctx
            .data(|data| data.get_temp(egui::Id::new(("test-folder-name", &path))))
            .expect("the folder row is still drawn");
        rect.center()
    };
    let input = |time: f64, events: Vec<egui::Event>| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1300.0, 800.0),
        )),
        time: Some(time),
        events,
        ..egui::RawInput::default()
    };
    let click = |at: egui::Pos2| {
        [true, false].map(|pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        })
    };
    // Hover first, so the widget under the pointer is known, then click twice quickly. The
    // first click ticks the row, which moves the table: the second goes where the name is now.
    let at = name_at(&ctx);
    let _ = ctx.run(input(1.0, vec![egui::Event::PointerMoved(at)]), |ctx| {
        app.run_frame(ctx);
    });
    let _ = ctx.run(input(1.1, click(at).to_vec()), |ctx| app.run_frame(ctx));
    let _ = ctx.run(input(1.15, Vec::new()), |ctx| app.run_frame(ctx));
    let at = name_at(&ctx);
    let _ = ctx.run(input(1.18, vec![egui::Event::PointerMoved(at)]), |ctx| {
        app.run_frame(ctx);
    });
    let _ = ctx.run(input(1.2, click(at).to_vec()), |ctx| app.run_frame(ctx));
    let _ = ctx.run(input(1.5, Vec::new()), |ctx| app.run_frame(ctx));
    assert!(
        app.expanded_explorer
            .contains(&crate::screens::path_key(&path)),
        "the folder opened"
    );
    assert_idle(&app);
}

/// A folder whose walk certainly outlasts the first progress tick (150 ms): the registry of
/// cargo's own home, which holds every dependency this very test was built from. Read only.
fn big_tree() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|home| PathBuf::from(home).join(".cargo"))
        })?;
    let registry = home.join("registry").join("src");
    registry.is_dir().then_some(registry)
}

#[test]
fn a_walk_stopped_after_its_first_tick_reports_nothing_but_the_stop() {
    let Some(root) = big_tree() else {
        return; // no cargo registry here: nothing is big enough to still be walking
    };
    let stop = Arc::new(AtomicBool::new(false));
    let rx = crate::scan_job::spawn(root.clone(), Arc::clone(&stop));
    let (mut ticks, mut trees, mut finished) = (0, 0, None);
    while let Ok(message) = rx.recv_timeout(std::time::Duration::from_secs(60)) {
        match message {
            crate::scan_job::ScanMsg::Progress(tick) => {
                ticks += 1;
                assert!(tick.root.is_none(), "no preview tree is built or sent");
                stop.store(true, Ordering::Relaxed);
            }
            crate::scan_job::ScanMsg::Tree(_) => trees += 1,
            crate::scan_job::ScanMsg::Finished(result) => {
                finished = Some(result);
                break;
            }
            _ => {}
        }
    }
    assert!(ticks >= 1, "the walk was still going at its first tick");
    assert_eq!(trees, 0, "a walk stopped midway sends no tree");
    assert_eq!(finished, Some(Err(crate::scan_job::STOPPED.to_owned())));
}
