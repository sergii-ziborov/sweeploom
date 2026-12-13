//! The header status pill and its widest width.

use eframe::egui::{self, Color32, Stroke};

use super::paint;
use crate::app::SweepLoomApp;
use crate::theme;
/// Width of the widest status pill, so the strip never reflows when the status changes.
///
/// The Paused text is reserved only while rewound, so the strip is unchanged while live.
pub(super) fn pill_max(ui: &egui::Ui, rewound: bool) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        "Observation gap".to_owned(),
        egui::FontId::proportional(12.5),
        Color32::WHITE,
    );
    let widest = galley.size().x + 34.0;
    if rewound {
        widest.max(super::status_paused::pill_reserve(ui))
    } else {
        widest
    }
}

/// Draw the pill. True when it was clicked while Paused: back to live.
pub(super) fn header_status(ui: &mut egui::Ui, app: &SweepLoomApp) -> bool {
    if let Some(pill) = crate::rewind::pill(app) {
        return super::status_paused::show(ui, app, &pill);
    }
    live_status(ui, app);
    false
}

fn live_status(ui: &mut egui::Ui, app: &SweepLoomApp) {
    let dark = ui.visuals().dark_mode;
    let (text, color, busy) = if app.apply_rx.is_some() {
        (
            "Cleaning up",
            paint::status_color(dark, [133, 86, 15], [240, 196, 110]),
            true,
        )
    } else if app.scanning {
        (
            "Scanning",
            paint::status_color(dark, [29, 107, 71], [120, 220, 160]),
            true,
        )
    } else if app.observation_gap() {
        (
            "Observation gap",
            paint::status_color(dark, [166, 61, 39], [250, 150, 120]),
            false,
        )
    } else {
        (
            "Live",
            paint::status_color(dark, [29, 107, 71], [120, 220, 160]),
            false,
        )
    };
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), color);
    let size = egui::vec2(galley.size().x + 34.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        13.0,
        theme::lerp(theme::chrome(), color, 0.14),
        Stroke::new(1.0_f32, theme::lerp(theme::chrome(), color, 0.4)),
        egui::StrokeKind::Inside,
    );
    let pulse = if busy {
        let t = ui.input(|input| input.time) as f32;
        0.55 + 0.45 * (t * 3.0).sin().abs()
    } else {
        1.0
    };
    painter.circle_filled(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        3.5,
        color.gamma_multiply(pulse),
    );
    painter.galley(
        egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let tip = format!(
        "Theme: {} · Power: {}",
        app.prefs.theme.label(),
        app.prefs.power.label()
    );
    response.on_hover_text(tip);
    if busy {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
}
