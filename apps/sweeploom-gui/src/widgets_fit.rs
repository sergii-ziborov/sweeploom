//! Page fitting: tiers, the trailing table block and the page wrapper (spec S.2).
//!
//! A page never scrolls. Its last block is either a table that takes the rest of
//! the height, or content that picks a smaller tier. Below the designed minimum
//! the page is drawn at that minimum inside one scroll area (the fallback).

use std::hash::Hash;

use eframe::egui::{
    self, Align, CornerRadius, Id, Layout, Rect, Sense, StrokeKind, UiBuilder, Vec2, vec2,
};

use super::Metric;
use crate::nav::Dest;
use crate::theme;

#[cfg(test)]
#[path = "widgets_fit_tests.rs"]
mod tests;

/// Smallest page the fitted layouts are designed for: window 880x600 at ui_scale 1.0.
pub const PAGE_MIN_W: f32 = 620.0;
/// See [`PAGE_MIN_W`].
pub const PAGE_MIN_H: f32 = 512.0;
/// Smallest trailing table body (4 rows of 30 px).
pub const TABLE_MIN: f32 = 120.0;
/// A 30 px egui_extras header row plus the theme's 8 px gap under it; trailing
/// callers subtract it. (The spec said 34; the theme spacing makes it 38.)
pub const TABLE_HEAD: f32 = 38.0;
/// Narrowest metric tile.
const TILE_MIN_W: f32 = 140.0;

/// How much a page can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Tier {
    /// Smallest: fold blocks and move secondary text into tooltips.
    Tight,
    /// Mid height.
    Compact,
    /// Everything shown.
    #[default]
    Roomy,
}

/// What the last drawn page measured.
#[derive(Clone, Copy, Debug, Default)]
pub struct PageFit {
    /// Tier the page chose.
    pub tier: Tier,
    /// Height the page was given.
    pub height: f32,
    /// Content height beyond the page (debug aid; 0 when it fits).
    pub overflow: f32,
    /// True when drawn at the minimum inside a scroll area.
    pub fallback: bool,
    /// True when a trailing block was drawn.
    pub trailing: bool,
    /// Height of that block.
    pub trailing_height: f32,
}

fn fit_id() -> Id {
    Id::new("sweeploom-page-fit")
}

fn update(ctx: &egui::Context, change: impl FnOnce(&mut PageFit)) {
    ctx.data_mut(|data| {
        let mut fit = data.get_temp::<PageFit>(fit_id()).unwrap_or_default();
        change(&mut fit);
        data.insert_temp(fit_id(), fit);
    });
}

/// General tier from a height and two thresholds `[roomy, compact]`.
#[must_use]
pub fn tier_for(height: f32, at: [f32; 2]) -> Tier {
    if height >= at[0] {
        Tier::Roomy
    } else if height >= at[1] {
        Tier::Compact
    } else {
        Tier::Tight
    }
}

/// Page tier: `tier_for(h, [700.0, 560.0])`.
#[must_use]
pub fn tier(height: f32) -> Tier {
    tier_for(height, [700.0, 560.0])
}

/// Tier of the page being drawn (set by `page`); Roomy outside a page.
#[must_use]
pub fn page_tier(ctx: &egui::Context) -> Tier {
    last(ctx).map_or(Tier::Roomy, |fit| fit.tier)
}

/// What the last page measured, for tests and the debug overflow line.
#[must_use]
pub fn last(ctx: &egui::Context) -> Option<PageFit> {
    ctx.data(|data| data.get_temp::<PageFit>(fit_id()))
}

/// Remaining height minus `reserve` (captions or bars drawn under the table),
/// never below `TABLE_MIN + TABLE_HEAD`.
#[must_use]
pub fn rest(ui: &egui::Ui, reserve: f32) -> f32 {
    (ui.available_height() - reserve).max(TABLE_MIN + TABLE_HEAD)
}

/// The last block: a child Ui of exactly `rest(reserve)` height. `add` gets the
/// child and the body height for a table (`height - TABLE_HEAD`).
pub fn trailing<R>(
    ui: &mut egui::Ui,
    reserve: f32,
    add: impl FnOnce(&mut egui::Ui, f32) -> R,
) -> R {
    let height = rest(ui, reserve);
    let size = vec2(ui.available_width(), height);
    let out = ui
        .allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(height);
            ui.set_max_height(height);
            add(ui, height - TABLE_HEAD)
        })
        .inner;
    mark_trailing(ui.ctx(), height);
    out
}

/// Record that the page ends in a table of `height`, for callers that size the
/// table themselves (`widgets::table_scroll_height`).
pub fn mark_trailing(ctx: &egui::Context, height: f32) {
    update(ctx, |fit| {
        fit.trailing = true;
        fit.trailing_height = height;
    });
}

/// A card of a fixed size whose contents are clipped to it.
pub fn card_fixed(ui: &mut egui::Ui, id: Id, size: Vec2, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(theme::LG);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    add(&mut child);
}

/// Two cards side by side, each exactly `height` tall, contents clipped to the
/// card. Callers use it only when `ui.available_width() >= 760`.
pub fn pair_fixed(
    ui: &mut egui::Ui,
    id: impl Hash,
    height: f32,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.id().with(id);
    let gap = theme::MD;
    let size = vec2((ui.available_width() - gap) / 2.0, height);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        card_fixed(ui, id.with(0u8), size, left);
        card_fixed(ui, id.with(1u8), size, right);
    });
}

/// A row of metric tiles, each `height` tall, always one row. A tile is never
/// narrower than 140; tiles that do not fit are left out.
pub fn metric_row(ui: &mut egui::Ui, tiles: &[Metric], height: f32) -> Option<Dest> {
    let gap = theme::MD;
    let room = ((ui.available_width() + gap) / (TILE_MIN_W + gap)).floor() as usize;
    let shown = &tiles[..room.clamp(1, tiles.len().max(1)).min(tiles.len())];
    if shown.is_empty() {
        return None;
    }
    let width = (ui.available_width() - gap * (shown.len() - 1) as f32) / shown.len() as f32;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for card in shown {
            let id = ui.id().with(&card.tile.label);
            let tile = super::fit_tile(ui, &card.tile, vec2(width, height));
            let response = super::pointer(tile);
            super::hover_stroke(ui, id, response.rect, response.hovered(), 10.0);
            if response.clicked() {
                clicked = Some(card.open);
            }
        }
    });
    clicked
}

/// Draw `draw` into `rect`, record the fit and flag overflow in debug builds.
fn draw_into(ui: &mut egui::Ui, rect: Rect, fallback: bool, draw: impl FnOnce(&mut egui::Ui)) {
    let tier = if fallback {
        Tier::Tight
    } else {
        tier(rect.height())
    };
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            fit_id(),
            PageFit {
                tier,
                height: rect.height(),
                fallback,
                ..PageFit::default()
            },
        );
    });
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    draw(&mut child);
    let overflow = (child.min_rect().bottom() - rect.bottom()).max(0.0);
    update(ui.ctx(), |fit| fit.overflow = overflow);
    #[cfg(debug_assertions)]
    if overflow > 1.0 && !fallback {
        flag_overflow(ui, rect);
    }
}

/// Debug builds only: a 2-px warning line where the page ran out of room.
#[cfg(debug_assertions)]
fn flag_overflow(ui: &egui::Ui, rect: Rect) {
    let stroke = egui::Stroke::new(2.0_f32, theme::tone(ui, super::Tone::Warn));
    ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
}

/// Wrap a whole page (chrome calls this once per frame).
pub fn page(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui)) {
    let avail = ui.available_size();
    if avail.y >= PAGE_MIN_H - 0.5 && avail.x >= PAGE_MIN_W - 0.5 {
        let rect = ui.available_rect_before_wrap();
        draw_into(ui, rect, false, draw);
        ui.advance_cursor_after_rect(rect);
        return;
    }
    egui::ScrollArea::both()
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            let size = vec2(avail.x.max(PAGE_MIN_W), PAGE_MIN_H);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            draw_into(ui, rect, true, draw);
        });
}

/// Body of a modal or other fixed rect drawn the same way (Inspector, node
/// modal). `min` is the smallest size the body is designed for; `at` are the
/// tier thresholds `[roomy, compact]` on the height of `rect`.
pub fn fixed(
    ui: &mut egui::Ui,
    rect: Rect,
    min: Vec2,
    at: [f32; 2],
    draw: impl FnOnce(&mut egui::Ui, Tier),
) {
    let tier = tier_for(rect.height(), at);
    let body = Rect::from_min_size(rect.min, rect.size().max(min));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    draw(&mut child, tier);
}
