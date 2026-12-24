//! Consistent pointer, hover outline and action affordance for Browser rows.

use eframe::egui::{self, Align2, FontId, Stroke, StrokeKind, vec2};

pub(super) fn finish_row(response: egui::Response) -> egui::Response {
    let response = crate::widgets::pointer(response);
    if response.hovered() {
        let painter = response
            .ctx
            .layer_painter(response.layer_id)
            .with_clip_rect(response.rect);
        let rect = response.rect.shrink2(vec2(2.0, 1.0));
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(1.0_f32, crate::theme::accent()),
            StrokeKind::Inside,
        );
        painter.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            Align2::CENTER_CENTER,
            "›",
            FontId::proportional(18.0),
            crate::theme::accent(),
        );
    }
    response
}
