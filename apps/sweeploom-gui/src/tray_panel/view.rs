//! The panel's viewport (D.3): created on the tray's monitor at its final size, visible from its
//! first frame, focused like a menu and closed on focus loss, Esc or an action.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, CornerRadius, Frame, Order, Stroke, StrokeKind, ViewportBuilder, ViewportClass,
    ViewportCommand, ViewportId,
};

use super::actions::{self, Action};
use super::focus::{self, Step};
use super::model::PanelInput;
use super::{Placed, TrayPanel, keys, rows};
use crate::app::SweepLoomApp;
use crate::theme;

/// The window title, unique among our windows: `find_own` looks the panel's HWND up by it.
pub(crate) const PANEL_TITLE: &str = "SweepLoom tray panel";

/// The panel's viewport id.
pub(super) fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("sweeploom-tray-panel")
}

/// Why the panel closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Close {
    /// Esc, the close button or no use at all.
    Dismissed,
    /// Focus went to another window (arms the re-open guard).
    FocusLost,
}

/// What one frame of the panel decided.
#[derive(Debug, Default)]
pub(super) struct Outcome {
    /// An action chosen by a click, Enter or a mnemonic.
    pub(super) action: Option<Action>,
    /// The panel should close.
    pub(super) close: Option<Close>,
}

fn builder(placed: &Placed) -> ViewportBuilder {
    let builder = ViewportBuilder::default()
        .with_title(PANEL_TITLE)
        .with_decorations(false)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_inner_size(placed.size);
    match placed.pos {
        Some(pos) => builder.with_position(pos),
        None => builder,
    }
}

/// Draw the panel for one frame. The viewport is only created while this is called.
pub(super) fn show(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let input = app
        .tray_panel
        .shot_input()
        .unwrap_or_else(|| PanelInput::of(app));
    let ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
    app.tray_panel.layout(input.size(), ctx.zoom_factor(), ppp);
    reposition(&mut app.tray_panel, ctx);
    let Some(initial) = app.tray_panel.initial else {
        return;
    };
    let panel = &mut app.tray_panel;
    let outcome = ctx.show_viewport_immediate(viewport_id(), builder(&initial), |ctx, class| {
        body(ctx, class, panel, &input)
    });
    ctx.request_repaint_after(super::REPAINT);
    let now = Instant::now();
    match outcome.close {
        Some(Close::FocusLost) => app.tray_panel.close(now, true),
        Some(Close::Dismissed) => app.tray_panel.close(now, false),
        None => {}
    }
    if let Some(action) = outcome.action {
        let closes = action.closes(&input);
        actions::apply(app, ctx, &action, input.vault);
        if closes {
            app.tray_panel.close(now, false);
        }
    }
    if !app.tray_panel.open {
        // The next frame must run so the viewport is dropped.
        ctx.request_repaint();
    }
}

/// Move the open panel when its size or the monitor's scale changed: physical pixels through
/// `SetWindowPos` when the window handle is known, else the viewport commands.
fn reposition(panel: &mut TrayPanel, ctx: &egui::Context) {
    if !std::mem::take(&mut panel.moved) {
        return;
    }
    let Some(placed) = panel.placed else {
        return;
    };
    if let (Some(hwnd), Some(rect)) = (panel.hwnd, placed.rect)
        && sweeploom_oskit::window::place_popup(hwnd, rect)
    {
        return;
    }
    if let Some(pos) = placed.pos {
        ctx.send_viewport_cmd_to(viewport_id(), ViewportCommand::OuterPosition(pos));
    }
    ctx.send_viewport_cmd_to(viewport_id(), ViewportCommand::InnerSize(placed.size));
}

impl TrayPanel {
    /// The panel's own window handle, found once by pid and title, for corners and foreground.
    fn find_window(&mut self) {
        if self.hwnd.is_some() || self.hwnd_tries >= 30 {
            return;
        }
        self.hwnd_tries += 1;
        if let Some(hwnd) = sweeploom_oskit::window::find_own(PANEL_TITLE) {
            self.hwnd = Some(hwnd);
            sweeploom_oskit::window::round_corners(hwnd);
            let _ = sweeploom_oskit::window::to_front(hwnd);
        }
    }

    /// Ask for focus like a menu does, and close when it is lost or never came.
    fn focus_step(&mut self, ctx: &egui::Context, now: Instant) -> Option<Close> {
        let has_focus = ctx.input(|input| input.viewport().focused) == Some(true);
        let over = ctx.input(|input| input.pointer.hover_pos().is_some());
        let open_for = self
            .opened_at
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        match self.focus.decide(has_focus, open_for, over) {
            Step::Wait => None,
            Step::Ask => {
                if let Some(hwnd) = self.hwnd {
                    let _ = sweeploom_oskit::window::to_front(hwnd);
                }
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                ctx.request_repaint_after(focus::RETRY);
                None
            }
            Step::Lost => Some(Close::FocusLost),
            Step::GiveUp => Some(Close::Dismissed),
        }
    }
}

/// One frame of the panel's own viewport (or, in shots, the embedded window).
pub(super) fn body(
    ctx: &egui::Context,
    class: ViewportClass,
    panel: &mut TrayPanel,
    input: &PanelInput,
) -> Outcome {
    if class != ViewportClass::Embedded {
        panel.find_window();
        if let Some(close) = panel.focus_step(ctx, Instant::now()) {
            return Outcome {
                close: Some(close),
                ..Outcome::default()
            };
        }
    }
    let items = input.focus_items();
    let pressed = keys::read(ctx, input);
    if pressed.close || ctx.input(|state| state.viewport().close_requested()) {
        return Outcome {
            close: Some(Close::Dismissed),
            ..Outcome::default()
        };
    }
    if let Some(step) = pressed.step {
        panel.pick = keys::step(panel.pick, items.len(), step);
    }
    let by_key = pressed.action.or_else(|| {
        pressed
            .enter
            .then(|| panel.pick.and_then(|at| items.get(at).cloned()))
            .flatten()
    });
    let clicked = draw(ctx, class, input, panel.pick);
    Outcome {
        action: by_key.or(clicked),
        close: None,
    }
}

/// The panel's card: a central panel in its own window, or a dimmed overlay in shots.
fn draw(
    ctx: &egui::Context,
    class: ViewportClass,
    input: &PanelInput,
    pick: Option<usize>,
) -> Option<Action> {
    if class != ViewportClass::Embedded {
        let frame = Frame::NONE;
        return egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| card(ui, 0, input, pick))
            .inner;
    }
    ctx.layer_painter(egui::LayerId::new(Order::Middle, egui::Id::new("tray-dim")))
        .rect_filled(ctx.content_rect(), 0, egui::Color32::from_black_alpha(120));
    egui::Window::new("SweepLoom tray panel")
        .title_bar(false)
        .resizable(false)
        .frame(Frame::NONE)
        .fixed_size(input.size())
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| card(ui, theme::RADIUS_LG, input, pick))
        .and_then(|shown| shown.inner)
        .flatten()
}

/// The background, the rows and the hairline border.
fn card(ui: &mut egui::Ui, radius: u8, input: &PanelInput, pick: Option<usize>) -> Option<Action> {
    let rect = ui.max_rect();
    let radius = CornerRadius::same(radius);
    ui.painter().rect_filled(rect, radius, theme::card_fill(ui));
    let action = rows::draw(ui, input, pick);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(1.0_f32, theme::border_strong(ui)),
        StrokeKind::Inside,
    );
    action
}
