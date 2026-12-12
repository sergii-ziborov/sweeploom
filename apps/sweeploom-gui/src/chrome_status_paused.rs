//! The Paused pill: two bars in place of the dot, Caution tone, one click back to live.

use eframe::egui::{self, Color32, Stroke};

use super::paint;
use crate::app::SweepLoomApp;
use crate::rewind::PillText;
use crate::theme;

fn tone(dark: bool) -> Color32 {
    paint::status_color(dark, [133, 86, 15], [240, 196, 110])
}

/// `Paused \u{b7} 2 m 14 s ago` on a wide page, else without "ago".
fn label(age: &str, wide: bool) -> String {
    if wide {
        format!("Paused \u{b7} {age} ago")
    } else {
        format!("Paused \u{b7} {age}")
    }
}

fn measure(ui: &egui::Ui, text: String) -> f32 {
    let font = egui::FontId::proportional(12.5);
    ui.painter()
        .layout_no_wrap(text, font, Color32::WHITE)
        .size()
        .x
        + 34.0
}

/// Width of the widest Paused pill (`59 m 59 s`). The header reserves it only
/// while rewound, so the tab strip is unchanged while live.
pub(super) fn pill_reserve(ui: &egui::Ui) -> f32 {
    measure(ui, label("59 m 59 s", crate::rewind::wide_page(ui.ctx())))
}

/// Draw the pill. True when it was clicked: back to live.
pub(super) fn show(ui: &mut egui::Ui, app: &SweepLoomApp, pill: &PillText) -> bool {
    let dark = ui.visuals().dark_mode;
    let color = tone(dark);
    let text = label(&pill.age, crate::rewind::wide_page(ui.ctx()));
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(text, font, color);
    let size = egui::vec2(galley.size().x + 34.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter();
    painter.rect(
        rect,
        13.0,
        theme::lerp(theme::chrome(), color, 0.14),
        Stroke::new(1.0_f32, theme::lerp(theme::chrome(), color, 0.4)),
        egui::StrokeKind::Inside,
    );
    // Two 2 x 7 bars where the dot is.
    let mid = egui::pos2(rect.left() + 14.0, rect.center().y);
    for dx in [-2.5_f32, 1.5] {
        let bar = egui::Rect::from_min_size(
            egui::pos2(mid.x + dx - 0.5, mid.y - 3.5),
            egui::vec2(2.0, 7.0),
        );
        painter.rect_filled(bar, 0.5, color);
    }
    painter.galley(
        egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let mut tip = format!(
        "Showing {}. Click, press Esc or Shift+End to go back to live.",
        pill.at
    );
    if !crate::rewind::timeline_screen(app) {
        tip.push_str("\nThis screen always shows now.");
    }
    let response = crate::widgets::pointer(response).on_hover_text(tip);
    // The age ticks once a second.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(1));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(wide_window: f32) -> (f32, f32, f32) {
        let ctx = egui::Context::default();
        let mut out = (0.0, 0.0, 0.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(wide_window, 600.0),
            )),
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    inner_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(wide_window, 600.0),
                    )),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let live = super::super::status::pill_max(ui, false);
                let paused = super::super::status::pill_max(ui, true);
                out = (live, paused, measure(ui, "Observation gap".to_owned()));
            });
        });
        out
    }

    #[test]
    fn the_paused_width_is_reserved_only_while_rewound() {
        for window in [880.0, 1360.0] {
            let (live, paused, observation) = measured(window);
            assert_eq!(
                live, observation,
                "live: the strip budget is unchanged at {window}"
            );
            assert!(
                paused > live,
                "rewound reserves the Paused text at {window}"
            );
            assert!(
                paused - live < 70.0,
                "and not much more: {} at {window}",
                paused - live
            );
        }
    }

    #[test]
    fn the_long_text_needs_a_wide_page_and_the_short_one_is_shorter() {
        assert_eq!(label("2 m 14 s", true), "Paused \u{b7} 2 m 14 s ago");
        assert_eq!(label("2 m 14 s", false), "Paused \u{b7} 2 m 14 s");
        let (narrow, _, _) = measured(880.0);
        assert!(narrow > 0.0);
    }
}
