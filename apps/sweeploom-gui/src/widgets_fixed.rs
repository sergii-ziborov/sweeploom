//! Bodies of modals and other fixed rects, drawn like a page: a tier from the
//! height, an overflow measurement, and below the designed minimum one fixed
//! picture inside a scroll area (spec S.2, S.9).

use eframe::egui::{self, Align, Id, Layout, Rect, Sense, UiBuilder, Vec2, vec2};

use super::{PageFit, Tier, tier_for};

fn fixed_id() -> Id {
    Id::new("sweeploom-fixed-fit")
}

fn record(ctx: &egui::Context, fit: PageFit) {
    ctx.data_mut(|data| data.insert_temp(fixed_id(), fit));
}

/// What the last fixed body measured, for tests.
#[cfg(test)]
#[must_use]
pub fn last_fixed(ctx: &egui::Context) -> Option<PageFit> {
    ctx.data(|data| data.get_temp::<PageFit>(fixed_id()))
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
    draw_in(ui, body, rect, tier, false, draw);
}

/// [`fixed`] that never shrinks below `min_height`: when `rect` is shorter,
/// the body is drawn at `min_height`, at the smallest tier, inside a scroll
/// area, so the user scrolls one fixed picture.
pub fn fixed_scrolled(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    rect: Rect,
    min_height: f32,
    at: [f32; 2],
    draw: impl FnOnce(&mut egui::Ui, Tier),
) {
    if rect.height() >= min_height - 0.5 {
        fixed(ui, rect, Vec2::ZERO, at, draw);
        return;
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(rect.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let (body, _) = ui.allocate_exact_size(vec2(rect.width(), min_height), Sense::hover());
            draw_in(ui, body, body, Tier::Tight, true, draw);
        });
}

fn draw_in(
    ui: &mut egui::Ui,
    body: Rect,
    clip: Rect,
    tier: Tier,
    fallback: bool,
    draw: impl FnOnce(&mut egui::Ui, Tier),
) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(clip.intersect(ui.clip_rect()));
    draw(&mut child, tier);
    let overflow = (child.min_rect().bottom() - body.bottom()).max(0.0);
    record(
        ui.ctx(),
        PageFit {
            tier,
            height: clip.height(),
            overflow,
            fallback,
            ..PageFit::default()
        },
    );
}
