//! The bar's small controls: glyph buttons, "Back to live" and the window chip.
//! Controls keep the same position as the timeline changes mode.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke};

use crate::app::SweepLoomApp;
use crate::prefs_rewind::RewindWindow;
use crate::theme;
use crate::widgets;

/// Edge of a glyph button.
pub(super) const BUTTON: f32 = 26.0;
/// Width of the window chip.
pub(super) const CHIP_W: f32 = 64.0;
/// Height of "Back to live" and the chip.
pub(super) const CONTROL_H: f32 = 26.0;

/// What a glyph button shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Glyph {
    /// A bar and a triangle pointing left.
    StepBack,
    /// Two bars.
    Pause,
    /// A triangle pointing right.
    Play,
    /// A triangle pointing right and a bar.
    StepForward,
}

/// A 26 x 26 glyph button at `rect`. Disabled buttons draw faded and do not click.
pub(super) fn glyph_button(
    ui: &mut egui::Ui,
    rect: Rect,
    glyph: Glyph,
    enabled: bool,
    tip: &str,
) -> egui::Response {
    let id = ui.id().with(("rewind-glyph", glyph as u8));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    let ink = ui.visuals().text_color();
    let ink = if enabled {
        ink
    } else {
        ink.gamma_multiply(0.35)
    };
    if enabled && response.hovered() {
        ui.painter().rect_filled(
            rect,
            theme::RADIUS_SM,
            theme::lerp(theme::inset(ui), theme::accent(), 0.12),
        );
    }
    paint_glyph(ui.painter(), rect.center(), glyph, ink);
    let response = response.on_hover_text(tip);
    if enabled {
        widgets::pointer(response)
    } else {
        response
    }
}

/// A 10 x 10 glyph centered at `c`.
fn paint_glyph(painter: &egui::Painter, c: Pos2, glyph: Glyph, ink: Color32) {
    let triangle = |left: f32, right: f32, forward: bool| {
        let (a, b) = if forward {
            (left, right)
        } else {
            (right, left)
        };
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(c.x + a, c.y - 5.0),
                Pos2::new(c.x + b, c.y),
                Pos2::new(c.x + a, c.y + 5.0),
            ],
            ink,
            Stroke::NONE,
        ));
    };
    let bar = |x: f32| {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(c.x + x, c.y - 5.0), egui::vec2(2.0, 10.0)),
            0.5,
            ink,
        );
    };
    match glyph {
        Glyph::StepBack => {
            bar(-5.0);
            triangle(-2.0, 5.0, false);
        }
        Glyph::Pause => {
            bar(-4.0);
            bar(2.0);
        }
        Glyph::Play => triangle(-3.0, 5.0, true),
        Glyph::StepForward => {
            triangle(-5.0, 2.0, true);
            bar(3.0);
        }
    }
}

fn live_ink(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        theme::accent_soft()
    } else {
        theme::accent()
    }
}

/// Width of "Back to live": the text plus 10 px on each side (about 90).
pub(super) fn live_width(ui: &egui::Ui) -> f32 {
    ui.painter()
        .layout_no_wrap(
            "Back to live".to_owned(),
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        )
        .size()
        .x
        + 20.0
}

/// The "Back to live" button at `rect`: accent outline on a faint accent fill.
pub(super) fn live_button(ui: &mut egui::Ui, rect: Rect) -> egui::Response {
    let id = ui.id().with("rewind-back-to-live");
    let response = ui.interact(rect, id, Sense::click());
    let accent = theme::accent();
    let fill = accent.gamma_multiply(if response.hovered() { 0.28 } else { 0.16 });
    ui.painter().rect(
        rect,
        theme::RADIUS_SM,
        fill,
        Stroke::new(1.0_f32, accent),
        egui::StrokeKind::Inside,
    );
    let galley = ui.painter().layout_no_wrap(
        "Back to live".to_owned(),
        egui::FontId::proportional(12.0),
        live_ink(ui),
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, live_ink(ui));
    widgets::pointer(response).on_hover_text("Go back to the live view (Shift+End or Esc)")
}

/// The window chip at `rect`: "10 min" and a small arrow. A click opens the
/// choices; picking one saves it to the prefs.
pub(super) fn window_chip(ui: &mut egui::Ui, rect: Rect, app: &mut SweepLoomApp) {
    let id = ui.id().with("rewind-window-chip");
    let response = ui.interact(rect, id, Sense::click());
    let fill = if response.hovered() {
        theme::lerp(theme::inset(ui), theme::accent(), 0.12)
    } else {
        theme::inset(ui)
    };
    ui.painter().rect(
        rect,
        theme::RADIUS_SM,
        fill,
        theme::card_stroke(ui),
        egui::StrokeKind::Inside,
    );
    let ink = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(
        app.prefs.rewind.label().to_owned(),
        egui::FontId::proportional(12.0),
        ink,
    );
    let at = Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ink);
    let tip = rect.right() - 9.0;
    ui.painter().add(Shape::convex_polygon(
        vec![
            Pos2::new(tip - 3.5, rect.center().y - 1.5),
            Pos2::new(tip + 3.5, rect.center().y - 1.5),
            Pos2::new(tip, rect.center().y + 2.5),
        ],
        theme::muted(ui),
        Stroke::NONE,
    ));
    let response = widgets::pointer(response).on_hover_text("How far back the timeline reaches");
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            window_menu(ui, app);
        });
}

/// The window choices. A pick is saved to the prefs. Returns where each choice sits.
pub(super) fn window_menu(ui: &mut egui::Ui, app: &mut SweepLoomApp) -> Vec<(RewindWindow, Rect)> {
    ui.set_min_width(CHIP_W);
    let mut rects = Vec::new();
    for window in RewindWindow::ALL {
        let picked = app.prefs.rewind.window == window;
        let response = ui.selectable_label(picked, window.label());
        rects.push((window, response.rect));
        if response.clicked() && !picked {
            app.prefs.rewind.window = window;
            app.persist_prefs();
        }
    }
    rects
}
