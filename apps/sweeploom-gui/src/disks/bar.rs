//! The disk bar: partition segments drawn in proportion. Owner: D3.
//!
//! **Stub.** Plain rectangles in proportion, with click selection.

use eframe::egui::{self, Rect, Sense, Vec2, vec2};
use sweeploom_disks::{BarPart, Extent};

use super::colors;

/// Draw `parts` side by side across the available width. Returns the extent of a clicked segment.
pub(crate) fn paint_bar(
    ui: &mut egui::Ui,
    id: egui::Id,
    parts: &[BarPart],
    height: f32,
    selected: Option<Extent>,
) -> Option<Extent> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let span: u64 = parts.iter().map(|part| part.extent.size).sum();
    if span == 0 {
        return None;
    }
    let mut clicked = None;
    let mut x = rect.left();
    let mut data_volumes = 0;
    for (index, part) in parts.iter().enumerate() {
        let w = width * (part.extent.size as f32 / span as f32);
        let cell = Rect::from_min_size(
            egui::pos2(x, rect.top()),
            Vec2::new((w - 2.0).max(1.0), height),
        );
        x += w;
        let fill = colors::part_fill(ui, part, data_volumes);
        if part.used.is_some() {
            data_volumes += 1;
        }
        ui.painter().rect_filled(cell, 3.0, fill);
        if selected == Some(part.extent) {
            ui.painter().rect_stroke(
                cell,
                3.0,
                egui::Stroke::new(2.0_f32, crate::theme::accent()),
                egui::StrokeKind::Outside,
            );
        }
        if ui.interact(cell, id.with(index), Sense::click()).clicked() {
            clicked = Some(part.extent);
        }
    }
    clicked
}
