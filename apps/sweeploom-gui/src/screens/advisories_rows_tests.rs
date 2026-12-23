use eframe::egui;

use super::*;

#[test]
fn two_thousand_logical_rows_render_only_the_visible_callbacks() {
    let ctx = egui::Context::default();
    let mut rendered = 0;
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(880.0, 600.0),
            )),
            ..egui::RawInput::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                virtualized(ui, 2_000, |ui, index| {
                    rendered += 1;
                    ui.label(format!("Row {index}"));
                });
            });
        },
    );
    assert!(rendered > 0);
    assert!(rendered < 100, "rendered {rendered} of 2,000 rows");
}
