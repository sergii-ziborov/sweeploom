//! The metric tile row (frozen, Add-on M0): `metric_row` moved here unchanged, plus
//! `metric_row_pick`, which says which tile was clicked.

use eframe::egui::{self, vec2};

use super::TILE_MIN_W;
use crate::nav::Dest;
use crate::theme;
use crate::widgets::Metric;

/// How many of `total` tiles fit in `width`: a tile is never narrower than 140.
#[must_use]
pub fn tiles_that_fit(width: f32, total: usize) -> usize {
    let gap = theme::MD;
    let room = ((width + gap) / (TILE_MIN_W + gap)).floor() as usize;
    room.clamp(1, total.max(1)).min(total)
}

/// A row of metric tiles, each `height` tall, always one row. A tile is never
/// narrower than 140; tiles that do not fit are left out.
pub fn metric_row(ui: &mut egui::Ui, tiles: &[Metric], height: f32) -> Option<Dest> {
    metric_row_pick(ui, tiles, height).map(|index| tiles[index].open)
}

/// The same row, answering with the index (into `tiles`) of the tile that was clicked.
pub fn metric_row_pick(ui: &mut egui::Ui, tiles: &[Metric], height: f32) -> Option<usize> {
    let gap = theme::MD;
    let shown = tiles_that_fit(ui.available_width(), tiles.len());
    if shown == 0 {
        return None;
    }
    let width = (ui.available_width() - gap * (shown - 1) as f32) / shown as f32;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, card) in tiles[..shown].iter().enumerate() {
            let id = ui.id().with(&card.tile.label);
            let tile = crate::widgets::fit_tile(ui, &card.tile, vec2(width, height));
            let response = crate::widgets::pointer(tile);
            crate::widgets::hover_stroke(ui, id, response.rect, response.hovered(), 10.0);
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_tiles_show_at_the_minimum_page_and_all_six_on_a_wide_one() {
        assert_eq!(tiles_that_fit(620.0, 6), 4);
        assert_eq!(tiles_that_fit(1200.0, 6), 6);
        assert_eq!(tiles_that_fit(1200.0, 4), 4);
        assert_eq!(tiles_that_fit(100.0, 6), 1, "at least one tile");
        assert_eq!(tiles_that_fit(900.0, 0), 0);
        assert_eq!(tiles_that_fit(747.0, 6), 4);
        assert_eq!(tiles_that_fit(748.0, 6), 5, "5 x 140 + 4 x 12");
    }
}
