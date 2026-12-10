//! One-line legend for cards that must not grow: items are added until the width runs
//! out, then a "+N" chip whose tooltip lists the rest.

use eframe::egui::{self, Align2, FontId, Sense};

use super::Segment;
use crate::theme;

const HEIGHT: f32 = 18.0;
const GAP: f32 = 14.0;

fn width_of(ui: &egui::Ui, text: &str, font: &FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
        .size()
        .x
}

/// Swatch, label and value per segment, on one line of 18.
pub fn legend_line(ui: &mut egui::Ui, segments: &[Segment]) {
    let shown: Vec<&Segment> = segments.iter().filter(|s| s.value > 0.0).collect();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), Sense::hover());
    let font = FontId::proportional(12.5);
    let ink = ui.visuals().text_color();
    let muted = theme::muted(ui);
    let edge = theme::border_strong(ui).gamma_multiply(0.5);
    let reserve = width_of(ui, "+99", &font) + 14.0;
    let mut x = rect.left();
    let mut drawn = 0;
    for (index, segment) in shown.iter().enumerate() {
        let label = width_of(ui, &segment.label, &font);
        let detail = width_of(ui, &segment.detail, &font);
        let need = 16.0 + label + 6.0 + detail;
        let last = index + 1 == shown.len();
        let room = rect.right() - x - if last { 0.0 } else { reserve };
        if need > room && drawn > 0 {
            break;
        }
        if need > room {
            // The only item that fits is the first: keep it, clipped.
            let clip = rect.with_min_x(x);
            paint_item(ui, clip, x, segment, (&font, ink, muted, edge));
            drawn += 1;
            break;
        }
        paint_item(ui, rect, x, segment, (&font, ink, muted, edge));
        x += need + GAP;
        drawn += 1;
    }
    let hidden = shown.len() - drawn;
    if hidden > 0 {
        let text = format!("+{hidden}");
        let at = egui::pos2(rect.right() - 2.0, rect.center().y);
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, text, font.clone(), muted);
        let rest: Vec<String> = shown[drawn..]
            .iter()
            .map(|s| format!("{}  {}", s.label, s.detail))
            .collect();
        response.on_hover_text(rest.join("\n"));
    }
}

fn paint_item(
    ui: &egui::Ui,
    clip: egui::Rect,
    x: f32,
    segment: &Segment,
    (font, ink, muted, edge): (&FontId, egui::Color32, egui::Color32, egui::Color32),
) {
    let painter = ui.painter().with_clip_rect(clip);
    let y = clip.center().y;
    let swatch = egui::Rect::from_center_size(egui::pos2(x + 5.0, y), egui::vec2(10.0, 10.0));
    painter.rect(
        swatch,
        3.0,
        segment.color,
        egui::Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );
    let label = painter.layout_no_wrap(segment.label.clone(), font.clone(), ink);
    let label_w = label.size().x;
    let top = y - label.size().y / 2.0;
    painter.galley(egui::pos2(x + 16.0, top), label, ink);
    let detail = painter.layout_no_wrap(segment.detail.clone(), font.clone(), muted);
    painter.galley(egui::pos2(x + 16.0 + label_w + 6.0, top), detail, muted);
}
