use super::*;
use crate::widgets::TileViz;

fn sample(viz: TileViz) -> StatTile {
    StatTile {
        icon: None,
        label: "CPU".to_owned(),
        value: "42%".to_owned(),
        sub: "8 cores busy".to_owned(),
        tone: Tone::Neutral,
        viz,
    }
}

/// Draw the tile in a card `width` x `height` and report its rects.
fn rects(width: f32, height: f32, tile: &StatTile) -> (Rect, TileRects) {
    let ctx = egui::Context::default();
    let mut out = None;
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width + 40.0, height + 40.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let (response, parts) = fit_tile_rects(ui, tile, egui::vec2(width, height));
                    out = Some((response.rect, parts));
                });
        });
    }
    out.expect("the tile was drawn")
}

fn vizzes() -> [TileViz; 3] {
    [
        TileViz::None,
        TileViz::Meter(0.4),
        TileViz::Trend(vec![10.0, 40.0, 20.0, 60.0], Some(100.0)),
    ]
}

#[test]
fn parts_stack_without_overlap_at_every_height() {
    for viz in vizzes() {
        let tile = sample(viz);
        for width in [140.0, 200.0, 320.0] {
            let mut last = (false, 0.0_f32);
            for step in 0..=84 {
                let height = 76.0 + step as f32;
                let (card, r) = rects(width, height, &tile);
                let fence = card.shrink2(egui::vec2(16.0, 14.0));
                let case = format!("w{width} h{height} {:?}", tile.viz);
                assert!(r.label.bottom() <= r.value.top(), "{case}");
                let mut above = r.value.bottom();
                for part in [r.sub, r.chart].into_iter().flatten() {
                    assert!(above + 2.0 <= part.top() + 0.01, "{case}");
                    above = part.bottom();
                }
                for part in [r.label, r.value].into_iter().chain(r.sub).chain(r.chart) {
                    assert!(fence.contains_rect(part.shrink(0.01)), "{case} {part:?}");
                }
                let now = (r.sub.is_some(), r.chart.map_or(0.0, |c| c.height()));
                assert!(now.0 || !last.0, "sub vanished as the card grew: {case}");
                assert!(now.1 >= last.1, "chart shrank as the card grew: {case}");
                last = now;
            }
        }
    }
}

#[test]
fn a_short_card_moves_the_sub_line_to_a_tooltip() {
    let (_, r) = rects(200.0, 76.0, &sample(TileViz::Trend(vec![1.0, 2.0], None)));
    assert!(r.sub.is_none() && r.chart.is_none());
}

#[test]
fn a_tall_card_shows_sub_and_a_chart() {
    let (_, r) = rects(200.0, 126.0, &sample(TileViz::Trend(vec![1.0, 2.0], None)));
    assert!(r.sub.is_some() && r.chart.is_some());
}
