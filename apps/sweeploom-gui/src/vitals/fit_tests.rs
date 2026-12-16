//! Fit (addendum 4.9, 11.3): every modal tab at the smallest window (880x600, modal 704x516) and a
//! large one (1360x860, modal 1040x740) keeps its body inside the frame; only the trailing table
//! scrolls. Drawn on the busy fixture so every table has more rows than fit.

use eframe::egui::{self, Pos2, Rect, vec2};

use super::{Focus, Vital, frame};
use crate::chrome::layout_fixtures::busy_app;
use crate::nav::Nav;
use crate::widgets::modal::size_for;

/// `(body height, overflow)` of `vital`/`tab` drawn in a `window`-sized app.
fn measure(vital: Vital, tab: super::Tab, window: egui::Vec2) -> (f32, f32) {
    measure_with(vital, tab, window, |_| {})
}

/// `measure` after `prep` changed the app (the fake host, for one).
fn measure_with(
    vital: Vital,
    tab: super::Tab,
    window: egui::Vec2,
    prep: impl FnOnce(&mut crate::app::SweepLoomApp),
) -> (f32, f32) {
    let mut app = busy_app(16);
    prep(&mut app);
    app.nav = Nav::Overview;
    app.vitals
        .open(vital, Some(tab), Focus::None, None, Nav::Overview);
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, &mut app));
    }
    assert!(app.vitals.is_open(), "{vital:?}/{tab:?} stays open");
    ctx.data(|d| d.get_temp::<(f32, f32)>(frame::fit_id()))
        .expect("the frame measured its body")
}

#[test]
fn the_frame_is_704_by_516_in_the_smallest_window_and_1040_by_740_in_a_large_one() {
    let near = |a: egui::Vec2, b: egui::Vec2| (a - b).length() < 0.5;
    assert!(near(size_for(vec2(880.0, 600.0)), vec2(704.0, 516.0)));
    assert!(near(size_for(vec2(1360.0, 860.0)), vec2(1040.0, 740.0)));
}

#[test]
fn every_modal_tab_fits_the_small_and_the_large_frame() {
    let mut failures = Vec::new();
    for window in [vec2(880.0, 600.0), vec2(1360.0, 860.0)] {
        for vital in Vital::ALL {
            for tab in vital
                .tabs_on(true)
                .iter()
                .copied()
                .chain([vital.first_tab()])
            {
                let (body, overflow) = measure(vital, tab, window);
                if overflow > 1.0 || body < 200.0 {
                    failures.push(format!(
                        "{vital:?}/{tab:?} at {}x{}: body {body:.0}, overflow {overflow:.1}",
                        window.x, window.y
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A graphics adapter with a reset, a nearly full pool, and a stopped card: the strip has four rows
/// and the cards have problem lines, and nothing may spill at either size.
#[test]
fn the_gpu_modal_with_problems_fits_every_tab_at_both_sizes() {
    use sweeploom_hostperf::fake::FakeSource;
    use sweeploom_hostperf::{HostSource, Want};
    let mut source = FakeSource::new(1).with_gpu_problems();
    let want = Want {
        gpu: true,
        mem_detail: false,
        cpu_detail: false,
    };
    let _ = source.read(want);
    let sick = source.read(want).gpu.expect("a GPU");
    let mut failures = Vec::new();
    for window in [vec2(880.0, 600.0), vec2(1360.0, 860.0)] {
        for tab in Vital::Gpu.tabs_on(true).iter().copied() {
            let sick = sick.clone();
            let (body, overflow) = measure_with(Vital::Gpu, tab, window, |app| {
                if let Some(now) = &mut app.vitals.latest {
                    now.reading.gpu = Some(sick);
                }
            });
            if overflow > 1.0 || body < 200.0 {
                failures.push(format!(
                    "Gpu/{tab:?} at {}x{}: body {body:.0}, overflow {overflow:.1}",
                    window.x, window.y
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
