//! Shared tokens of the metric modals (frozen, Add-on M0). The Inspector and the node modal keep
//! their own copies of these numbers. The metric modals (package O) are the callers, so dead-code
//! warnings are off for the module.
#![allow(dead_code)]

use eframe::egui::{self, Color32, CornerRadius, Frame, Shadow, Vec2, vec2};

use crate::theme;

/// Seconds the modal fades in.
pub const FADE_S: f32 = 0.12;
/// Header height.
pub const HEADER_H: f32 = 64.0;
/// Footer height.
pub const FOOTER_H: f32 = 48.0;
/// Padding inside the modal.
pub const PAD: f32 = 20.0;

/// The card surface: 14-pt radius, hairline and a soft shadow.
pub fn surface(ui: &egui::Ui) -> Frame {
    let dark = ui.visuals().dark_mode;
    Frame::new()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(CornerRadius::same(14))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 110 } else { 46 }),
        })
}

/// The veil behind the modal: 150 alpha dark (and cyber), 90 light. `over` is the lighter 60-alpha
/// veil used when another modal (the Inspector) already dims the page. `fade` runs 0 to 1.
#[must_use]
pub fn backdrop(ctx: &egui::Context, fade: f32, over: bool) -> Color32 {
    let heavy = ctx.style().visuals.dark_mode || theme::is_cyber();
    let alpha = if over {
        60.0
    } else if heavy {
        150.0
    } else {
        90.0
    };
    Color32::from_black_alpha((alpha * fade.clamp(0.0, 1.0)) as u8)
}

/// Size of a metric modal in a window of `screen`: 80 % by 86 %, within 640 to 1040 by 500 to 820,
/// and never larger than the window less 16.
#[must_use]
pub fn size_for(screen: Vec2) -> Vec2 {
    let fit = |share: f32, (lo, hi): (f32, f32), room: f32| {
        (room * share).clamp(lo, hi).min((room - 16.0).max(1.0))
    };
    vec2(
        fit(0.80, (640.0, 1040.0), screen.x),
        fit(0.86, (500.0, 820.0), screen.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_matches_the_spec_at_both_ends_and_never_exceeds_the_window() {
        assert_eq!(size_for(vec2(880.0, 600.0)), vec2(704.0, 516.0));
        let big = size_for(vec2(1360.0, 860.0));
        assert_eq!(big.x, 1040.0);
        assert!((big.y - 739.6).abs() < 0.1);
        assert_eq!(size_for(vec2(3000.0, 2000.0)), vec2(1040.0, 820.0));
        let tiny = size_for(vec2(400.0, 300.0));
        assert!(tiny.x <= 384.0 && tiny.y <= 284.0);
        assert_eq!(FOOTER_H + HEADER_H, 112.0);
    }

    #[test]
    fn the_veil_is_lighter_over_another_modal() {
        let ctx = egui::Context::default();
        let alpha = |over| backdrop(&ctx, 1.0, over).a();
        assert_eq!(alpha(true), 60);
        assert!(alpha(false) > alpha(true));
        assert_eq!(backdrop(&ctx, 0.0, false).a(), 0);
    }
}
