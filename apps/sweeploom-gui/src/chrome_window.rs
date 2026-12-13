//! Window frame drawn by the app: the header is the title bar.
//!
//! On Windows and Linux the native title bar is off (`with_decorations(false)`),
//! so the header row carries the minimize, maximize and close buttons, drags
//! the window, maximizes on double click, and the window edges resize it.
//! macOS keeps its native title bar and traffic lights.

use eframe::egui::{self, Color32, CursorIcon, Rect, Sense, Stroke, ViewportCommand};
use egui::viewport::ResizeDirection;

use crate::theme;

/// The app draws its own window controls (not on macOS).
pub(crate) const CUSTOM_FRAME: bool = cfg!(not(target_os = "macos"));

const BUTTON_W: f32 = 40.0;
const BUTTON_H: f32 = 30.0;
/// Width the three buttons take in the header row, gaps included.
pub(super) const BUTTONS_WIDTH: f32 = 3.0 * BUTTON_W + 12.0;
/// Pointer distance from a window edge that starts a resize.
const EDGE: f32 = 5.0;

/// Makes the empty part of the header drag the window and toggle maximize on
/// double click. Call before adding the header widgets, so they stay on top.
pub(super) fn title_bar_area(ui: &mut egui::Ui, panel: Rect) {
    if !CUSTOM_FRAME {
        return;
    }
    let response = ui.interact(panel, ui.id().with("title-bar"), Sense::click_and_drag());
    if response.double_clicked() {
        toggle_maximized(ui.ctx());
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Minimize, maximize or restore, and close, right to left.
pub(super) fn buttons(ui: &mut egui::Ui) {
    if !CUSTOM_FRAME {
        return;
    }
    let dark = ui.visuals().dark_mode;
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing.x = 2.0;
    if button(ui, Glyph::Close, dark).clicked() {
        // The same path as the native close button: tray mode may keep the app.
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let maximized = is_maximized(&ctx);
    let glyph = if maximized {
        Glyph::Restore
    } else {
        Glyph::Maximize
    };
    if button(ui, glyph, dark).clicked() {
        toggle_maximized(&ctx);
    }
    if button(ui, Glyph::Minimize, dark).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// Resize from the window edges, since the native frame is off.
pub(super) fn edge_resize(ctx: &egui::Context) {
    if !CUSTOM_FRAME || is_maximized(ctx) {
        return;
    }
    let (pos, pressed, screen) = ctx.input(|input| {
        (
            input.pointer.hover_pos(),
            input.pointer.primary_pressed(),
            input.viewport_rect(),
        )
    });
    let Some(direction) = pos.and_then(|pos| edge_at(screen, pos)) else {
        return;
    };
    ctx.set_cursor_icon(cursor(direction));
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn edge_at(screen: Rect, pos: egui::Pos2) -> Option<ResizeDirection> {
    let left = pos.x - screen.left() <= EDGE;
    let right = screen.right() - pos.x <= EDGE;
    let top = pos.y - screen.top() <= EDGE;
    let bottom = screen.bottom() - pos.y <= EDGE;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

fn cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized.unwrap_or(false))
}

fn toggle_maximized(ctx: &egui::Context) {
    let maximized = is_maximized(ctx);
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Glyph {
    const fn tip(self) -> &'static str {
        match self {
            Self::Minimize => "Minimize",
            Self::Maximize => "Maximize",
            Self::Restore => "Restore down",
            Self::Close => "Close",
        }
    }
}

fn button(ui: &mut egui::Ui, glyph: Glyph, dark: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(BUTTON_W, BUTTON_H), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = match (glyph, hovered, pressed) {
        (Glyph::Close, true, true) => Color32::from_rgb(170, 30, 24),
        (Glyph::Close, true, false) => Color32::from_rgb(196, 43, 28),
        (_, true, true) => theme::lerp(theme::chrome(), ink(dark), 0.22),
        (_, true, false) => theme::lerp(theme::chrome(), ink(dark), 0.12),
        _ => Color32::TRANSPARENT,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, fill);
    let color = if glyph == Glyph::Close && hovered {
        Color32::WHITE
    } else {
        theme::lerp(theme::chrome(), ink(dark), 0.78)
    };
    paint_glyph(painter, rect.center(), glyph, Stroke::new(1.0_f32, color));
    response.on_hover_text(glyph.tip())
}

const fn ink(dark: bool) -> Color32 {
    if dark { Color32::WHITE } else { Color32::BLACK }
}

fn paint_glyph(painter: &egui::Painter, center: egui::Pos2, glyph: Glyph, stroke: Stroke) {
    let h = 5.0;
    match glyph {
        Glyph::Minimize => {
            painter.line_segment(
                [center + egui::vec2(-h, 0.0), center + egui::vec2(h, 0.0)],
                stroke,
            );
        }
        Glyph::Maximize => {
            let rect = Rect::from_center_size(center, egui::vec2(2.0 * h, 2.0 * h));
            painter.rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Middle);
        }
        Glyph::Restore => {
            let back = Rect::from_min_size(center + egui::vec2(-h + 2.0, -h), egui::vec2(8.0, 8.0));
            let front =
                Rect::from_min_size(center + egui::vec2(-h, -h + 2.0), egui::vec2(8.0, 8.0));
            painter.line_segment([back.left_top(), back.right_top()], stroke);
            painter.line_segment([back.right_top(), back.right_bottom()], stroke);
            painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
        }
        Glyph::Close => {
            painter.line_segment(
                [center + egui::vec2(-h, -h), center + egui::vec2(h, h)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-h, h), center + egui::vec2(h, -h)],
                stroke,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners_map_to_resize_directions() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0));
        let at = |x, y| edge_at(screen, egui::pos2(x, y));
        assert_eq!(at(500.0, 400.0), None);
        assert_eq!(at(2.0, 400.0), Some(ResizeDirection::West));
        assert_eq!(at(998.0, 400.0), Some(ResizeDirection::East));
        assert_eq!(at(500.0, 1.0), Some(ResizeDirection::North));
        assert_eq!(at(500.0, 799.0), Some(ResizeDirection::South));
        assert_eq!(at(1.0, 1.0), Some(ResizeDirection::NorthWest));
        assert_eq!(at(999.0, 799.0), Some(ResizeDirection::SouthEast));
        assert_eq!(at(6.0, 400.0), None);
    }
}
