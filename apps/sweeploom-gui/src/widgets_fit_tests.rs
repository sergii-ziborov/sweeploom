use super::*;
use crate::nav::Dest;
use crate::widgets::Metric;
use crate::widgets::{StatTile, TileViz, Tone};

/// Run two frames of a bare central panel of `width` x `height`.
fn run(width: f32, height: f32, mut add: impl FnMut(&mut egui::Ui)) -> egui::Context {
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| add(ui));
        });
    }
    ctx
}

fn tile(label: &str) -> Metric {
    Metric {
        tile: StatTile {
            icon: None,
            label: label.to_owned(),
            value: "1".to_owned(),
            sub: String::new(),
            tone: Tone::Neutral,
            viz: TileViz::None,
        },
        open: Dest::Screen(crate::nav::Nav::Overview),
    }
}

#[test]
fn tiers_follow_the_thresholds() {
    assert_eq!(tier(700.0), Tier::Roomy);
    assert_eq!(tier(699.0), Tier::Compact);
    assert_eq!(tier(560.0), Tier::Compact);
    assert_eq!(tier(559.0), Tier::Tight);
    assert_eq!(tier_for(560.0, [560.0, 420.0]), Tier::Roomy);
    assert_eq!(tier_for(419.0, [560.0, 420.0]), Tier::Tight);
    assert!(Tier::Tight < Tier::Compact && Tier::Compact < Tier::Roomy);
}

#[test]
fn outside_a_page_the_tier_is_roomy() {
    let ctx = egui::Context::default();
    assert_eq!(page_tier(&ctx), Tier::Roomy);
    assert!(last(&ctx).is_none());
}

#[test]
fn rest_never_drops_below_four_rows_and_the_header() {
    let mut seen = Vec::new();
    run(900.0, 100.0, |ui| seen.push(rest(ui, 40.0)));
    assert!(
        seen.iter()
            .all(|h| (*h - (TABLE_MIN + TABLE_HEAD)).abs() < 0.01)
    );
    let mut tall = 0.0;
    run(900.0, 800.0, |ui| tall = rest(ui, 40.0));
    assert!((tall - 760.0).abs() < 0.01);
}

#[test]
fn a_page_at_the_minimum_fits_without_fallback() {
    let ctx = run(PAGE_MIN_W, PAGE_MIN_H, |ui| {
        page(ui, |ui| {
            ui.label("content");
        });
    });
    let fit = last(&ctx).expect("page fit");
    assert!(!fit.fallback && !fit.trailing);
    assert_eq!(fit.tier, Tier::Tight);
    assert!(fit.overflow < 1.0);
    assert_eq!(page_tier(&ctx), Tier::Tight);
}

#[test]
fn a_tall_window_is_roomy() {
    let ctx = run(1360.0, 860.0, |ui| page(ui, |_| {}));
    let fit = last(&ctx).expect("page fit");
    assert_eq!(fit.tier, Tier::Roomy);
    assert!((fit.height - 860.0).abs() < 0.01);
}

#[test]
fn below_the_minimum_the_page_falls_back_to_the_minimum() {
    let mut drawn = Vec2::ZERO;
    let ctx = run(500.0, 400.0, |ui| {
        page(ui, |ui| drawn = ui.max_rect().size());
    });
    let fit = last(&ctx).expect("page fit");
    assert!(fit.fallback);
    assert_eq!(fit.tier, Tier::Tight);
    assert!((drawn.x - PAGE_MIN_W).abs() < 0.01 && (drawn.y - PAGE_MIN_H).abs() < 0.01);
}

#[test]
fn content_taller_than_the_page_reports_overflow() {
    let ctx = run(900.0, 600.0, |ui| {
        page(ui, |ui| {
            ui.allocate_space(vec2(10.0, 900.0));
        });
    });
    assert!(last(&ctx).expect("page fit").overflow > 100.0);
}

#[test]
fn trailing_takes_the_rest_and_hands_out_the_body_height() {
    let mut body = 0.0;
    let ctx = run(900.0, 700.0, |ui| {
        page(ui, |ui| {
            ui.label("title");
            let before = ui.available_height();
            trailing(ui, 30.0, |ui, height| {
                body = height;
                assert!((ui.min_rect().height() - (before - 30.0)).abs() < 0.5);
            });
        });
    });
    let fit = last(&ctx).expect("page fit");
    assert!(fit.trailing);
    assert!((body - (fit.trailing_height - TABLE_HEAD)).abs() < 0.01);
    assert!(fit.overflow < 1.0, "a trailing block never overflows");
}

#[test]
fn pair_fixed_cards_are_exactly_as_tall_as_asked() {
    let heights = std::cell::RefCell::new(Vec::new());
    run(1000.0, 700.0, |ui| {
        pair_fixed(
            ui,
            "pair",
            120.0,
            |ui| {
                heights
                    .borrow_mut()
                    .push(ui.max_rect().height() + 2.0 * theme::LG)
            },
            |ui| {
                heights
                    .borrow_mut()
                    .push(ui.max_rect().height() + 2.0 * theme::LG)
            },
        );
    });
    let heights = heights.into_inner();
    assert_eq!(heights.len(), 4);
    assert!(heights.iter().all(|h| (*h - 120.0).abs() < 0.01));
}

#[test]
fn metric_row_stays_one_row_and_drops_tiles_that_do_not_fit() {
    let tiles: Vec<_> = (0..6).map(|i| tile(&format!("tile {i}"))).collect();
    let mut deltas = Vec::new();
    for width in [620.0, 1200.0] {
        run(width, 700.0, |ui| {
            let top = ui.cursor().top();
            assert!(metric_row(ui, &tiles, 96.0).is_none());
            deltas.push(ui.cursor().top() - top);
        });
    }
    assert!(
        deltas.iter().all(|d| *d >= 96.0 && *d < 106.0),
        "{deltas:?}"
    );
    assert!(metric_row_is_empty_safe());
}

fn metric_row_is_empty_safe() -> bool {
    let mut ok = false;
    run(900.0, 600.0, |ui| ok = metric_row(ui, &[], 96.0).is_none());
    ok
}

#[test]
fn fixed_picks_its_tier_from_the_rect() {
    let mut tiers = Vec::new();
    run(900.0, 900.0, |ui| {
        let at = [560.0, 420.0];
        for height in [600.0, 500.0, 400.0] {
            let rect = Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(500.0, height));
            fixed(ui, rect, vec2(500.0, 416.0), at, |_, tier| tiers.push(tier));
        }
    });
    assert_eq!(&tiers[..3], &[Tier::Roomy, Tier::Compact, Tier::Tight]);
}
