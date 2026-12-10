//! Layout tests: no page scrolls (spec S, F.2). Every screen and header tab is
//! drawn at the window sizes that sit on a tier or breakpoint edge, and the
//! page must report that it fits and, when it ends in a table, that the table
//! took the rest of the height.

use eframe::egui::{self, Pos2, Rect, Vec2, vec2};

use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::{self, TabKey};
use crate::widgets::fit::{self, PageFit, TABLE_HEAD, TABLE_MIN, Tier};

#[path = "layout_tests_metrics.rs"]
mod metrics;
#[path = "layout_tests_rules.rs"]
mod rules;
#[path = "layout_tests_scroll.rs"]
mod scroll;

const HEIGHTS: [f32; 6] = [512.0, 559.0, 560.0, 699.0, 700.0, 1000.0];
const WIDTHS: [f32; 6] = [620.0, 759.0, 760.0, 899.0, 900.0, 1400.0];

/// Window size for a content area: sidebar 212 and margins 48 across, header 52
/// and margins 36 down.
fn window(content: Vec2) -> Vec2 {
    content + vec2(260.0, 88.0)
}

/// Draw the whole window and report what the page measured.
fn measure(app: &mut SweepLoomApp, window: Vec2, scale: f32) -> PageFit {
    measure_with(app, window, scale, |_| {})
}

/// [`measure`] after `seed` has put state into the context.
fn measure_with(
    app: &mut SweepLoomApp,
    window: Vec2,
    scale: f32,
    seed: impl Fn(&egui::Context),
) -> PageFit {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, scale);
    seed(&ctx);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window / scale)),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
    }
    fit::last(&ctx).unwrap_or_default()
}

/// Every visible screen with each of its header tabs.
fn screens(app: &mut SweepLoomApp) -> Vec<(Nav, Option<TabKey>)> {
    let mut out = Vec::new();
    for nav in Nav::ALL.into_iter().filter(|nav| nav.visible()) {
        app.nav = nav;
        let header = top_tabs::declare(app);
        if header.tabs.is_empty() {
            out.push((nav, None));
        }
        out.extend(header.tabs.iter().map(|tab| (nav, Some(tab.key))));
    }
    out
}

fn open(app: &mut SweepLoomApp, nav: Nav, key: Option<TabKey>) {
    app.nav = nav;
    if let Some(key) = key {
        top_tabs::pick(app, key);
    }
}

/// Assert one case and return the failure text, if any.
fn check(app: &mut SweepLoomApp, nav: Nav, key: Option<TabKey>, content: Vec2) -> Option<String> {
    open(app, nav, key);
    let fit = measure(app, window(content), 1.0);
    let at = format!("{nav:?}/{key:?} at {}x{}", content.x, content.y);
    if fit.fallback || fit.overflow > 1.0 {
        return Some(format!(
            "{at}: overflow {:.1}, fallback {}",
            fit.overflow, fit.fallback
        ));
    }
    if rules::trailing(nav, key) && (!fit.trailing || fit.trailing_height < TABLE_MIN + TABLE_HEAD)
    {
        return Some(format!(
            "{at}: trailing {} ({:.0})",
            fit.trailing, fit.trailing_height
        ));
    }
    if nav == Nav::Overview {
        let want = fit::tier(content.y);
        if fit.tier != want {
            return Some(format!("{at}: tier {:?}, wanted {want:?}", fit.tier));
        }
    }
    None
}

fn sweep(sizes: &[Vec2]) -> Vec<String> {
    let mut app = super::layout_fixtures::busy_app(14);
    let mut failures = Vec::new();
    for (nav, key) in screens(&mut app) {
        for size in sizes {
            failures.extend(check(&mut app, nav, key, *size));
        }
    }
    failures
}

fn grid() -> Vec<Vec2> {
    HEIGHTS
        .iter()
        .flat_map(|h| WIDTHS.iter().map(move |w| vec2(*w, *h)))
        .collect()
}

#[test]
fn no_page_overflows_at_any_tier_edge() {
    let mut sizes = grid();
    sizes.push(vec2(1020.0, 712.0));
    sizes.push(vec2(620.0, 512.0));
    let failures = sweep(&sizes);
    assert!(
        failures.is_empty(),
        "{} cases:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The full sweep from the spec; run it with `--ignored`.
#[test]
#[ignore = "slow: run in the integration pass"]
fn no_page_overflows_in_the_full_sweep() {
    let mut sizes = Vec::new();
    let mut h = 512.0;
    while h <= 1000.0 {
        let mut w = 620.0;
        while w <= 1400.0 {
            sizes.push(vec2(w, h));
            w += 40.0;
        }
        h += 16.0;
    }
    let failures = sweep(&sizes);
    assert!(
        failures.is_empty(),
        "{} cases:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn the_overview_fits_every_core_count_with_and_without_the_banner() {
    for cores in [14, 16, 64] {
        let mut app = super::layout_fixtures::busy_app(cores);
        for content in [vec2(620.0, 512.0), vec2(1020.0, 712.0), vec2(1100.0, 772.0)] {
            let failure = check(&mut app, Nav::Overview, None, content);
            assert!(failure.is_none(), "{cores} cores: {failure:?}");
        }
    }
}

#[test]
fn a_larger_interface_size_falls_back_to_one_fixed_picture() {
    let mut app = super::layout_fixtures::busy_app(14);
    app.nav = Nav::Overview;
    let fit = measure(&mut app, vec2(880.0, 600.0), 1.6);
    assert!(fit.fallback, "{fit:?}");
    assert_eq!(fit.height, fit::PAGE_MIN_H);
    assert_eq!(fit.tier, Tier::Tight);
}

#[test]
fn the_unlocked_vault_fits_every_part_and_its_list_scrolls_inside() {
    let mut app = super::layout_fixtures::busy_app(14);
    super::layout_fixtures::unlock_vault(&mut app);
    for part in 0_usize..3 {
        for content in [
            vec2(620.0, 512.0),
            vec2(1020.0, 712.0),
            vec2(1400.0, 1000.0),
        ] {
            app.nav = Nav::Vault;
            let seed = |ctx: &egui::Context| {
                ctx.data_mut(|data| data.insert_temp(egui::Id::new("vault-list"), part));
            };
            let fit = measure_with(&mut app, window(content), 1.0, seed);
            let at = format!("part {part} at {}x{}: {fit:?}", content.x, content.y);
            assert!(!fit.fallback && fit.overflow <= 1.0, "{at}");
            assert!(
                fit.trailing && fit.trailing_height >= TABLE_MIN + TABLE_HEAD,
                "{at}"
            );
        }
    }
}
