//! Tests of the Vault glyph painters.
use eframe::egui::{self, Id, LayerId, Order};

use super::*;

#[test]
fn every_glyph_paints_something_and_stays_inside_its_square() {
    let square = Rect::from_min_size(pos2(40.0, 40.0), vec2(32.0, 32.0));
    let ctx = egui::Context::default();
    for glyph in VaultGlyph::ALL {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let layer = LayerId::new(Order::Foreground, Id::new("vault-glyph-test"));
            paint(&ctx.layer_painter(layer), glyph, square, Color32::WHITE);
        });
        let shapes: Vec<_> = output.shapes.iter().map(|clipped| &clipped.shape).collect();
        assert!(!shapes.is_empty(), "{glyph:?} painted nothing");
        let slack = square.expand(2.5);
        for shape in shapes {
            let bounds = shape.visual_bounding_rect();
            assert!(
                slack.contains_rect(bounds),
                "{glyph:?} spills out: {bounds:?}"
            );
        }
    }
}

#[test]
fn the_list_has_each_glyph_once() {
    let mut all = VaultGlyph::ALL.to_vec();
    all.dedup();
    assert_eq!(all.len(), 13);
}
