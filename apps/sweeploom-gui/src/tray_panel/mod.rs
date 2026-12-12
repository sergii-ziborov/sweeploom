//! The tray panel: a borderless always-on-top viewport on the tray's monitor (D.1-D.3). Frozen
//! signatures (Vault P0): `TrayPanel` and `frame`. Owner: package C.
//!
//! A right click on the tray icon opens it next to the icon. It is created on the icon's monitor
//! at its final size, takes focus like a menu, closes when focus goes elsewhere, and costs
//! nothing while closed.

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Vec2, pos2};

use crate::app::SweepLoomApp;

mod actions;
mod focus;
mod keys;
mod model;
mod paint;
mod place;
mod rows;
mod toggle_rule;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_flow;

pub(crate) use actions::{dest_of, lock_toggle, open};
pub(crate) use model::{PanelInput, nav_list};
pub(crate) use place::{PxPos, PxRect};

/// The click that opened the panel, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    icon: PxRect,
    cursor: PxPos,
}

/// Where the panel sits, in the units each API wants.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    /// Panel size in points, and the interface scale and monitor scale it was computed for.
    size_pt: Vec2,
    zoom: f32,
    ppp: f32,
    /// Position in the monitor's logical coordinates; `None` when no monitor is known.
    pos: Option<Pos2>,
    /// Size in logical coordinates.
    size: Vec2,
    /// The same rectangle in physical pixels.
    rect: Option<PxRect>,
}

impl Placed {
    fn compute(anchor: Option<Anchor>, size_pt: Vec2, zoom: f32, ppp: f32) -> Self {
        let none = Self {
            size_pt,
            zoom,
            ppp,
            pos: None,
            size: size_pt * zoom,
            rect: None,
        };
        let Some(anchor) = anchor else {
            return none;
        };
        let at = place::anchor_of(anchor.icon, anchor.cursor);
        let Some(mon) = sweeploom_oskit::monitor::at(at.x, at.y) else {
            return none;
        };
        let rect = place::place(anchor.icon, anchor.cursor, size_pt, zoom, &mon);
        let scale = mon.scale.max(0.1);
        Self {
            pos: Some(pos2(rect.x as f32 / scale, rect.y as f32 / scale)),
            size: Vec2::new(rect.w as f32 / scale, rect.h as f32 / scale),
            rect: Some(rect),
            ..none
        }
    }

    fn same_inputs(&self, other: &Self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        near(self.size_pt.x, other.size_pt.x)
            && near(self.size_pt.y, other.size_pt.y)
            && near(self.zoom, other.zoom)
            && near(self.ppp, other.ppp)
    }
}

/// Open state, anchor and focus bookkeeping of the panel.
#[derive(Debug, Default)]
pub(crate) struct TrayPanel {
    open: bool,
    anchor: Option<Anchor>,
    opened_at: Option<Instant>,
    /// When the panel last closed because it lost focus (the re-open guard).
    closed_by_focus_loss_at: Option<Instant>,
    focus: focus::Focus,
    /// Keyboard focus: an index into `PanelInput::focus_items`.
    pick: Option<usize>,
    /// Placement the viewport was created with, and the current one.
    initial: Option<Placed>,
    placed: Option<Placed>,
    moved: bool,
    hwnd: Option<isize>,
    hwnd_tries: u8,
    /// Last time the tray tooltip parts and the classic menu were refreshed.
    pub(crate) checked: Option<Instant>,
    /// Whether the main window was hidden when the tray menu was last refreshed.
    pub(crate) hidden_seen: bool,
    /// A fixed input and an expiry, for the `tray-panel` shots.
    shot: Option<(PanelInput, Instant)>,
}

impl TrayPanel {
    /// The panel is showing.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    fn open_at(&mut self, now: Instant, icon: PxRect, cursor: PxPos) {
        *self = Self {
            open: true,
            anchor: Some(Anchor { icon, cursor }),
            opened_at: Some(now),
            closed_by_focus_loss_at: self.closed_by_focus_loss_at,
            checked: self.checked,
            hidden_seen: self.hidden_seen,
            ..Self::default()
        };
    }

    fn close(&mut self, now: Instant, by_focus_loss: bool) {
        self.open = false;
        self.shot = None;
        self.pick = None;
        self.initial = None;
        self.placed = None;
        if by_focus_loss {
            self.closed_by_focus_loss_at = Some(now);
        }
    }

    /// A right click on the tray icon: open next to it, or close when already open. A click that
    /// closed the panel by taking its focus a moment ago must not reopen it (D.3).
    pub(crate) fn on_panel_click(&mut self, now: Instant, icon: PxRect, cursor: PxPos) {
        if self.open {
            self.close(now, false);
        } else if toggle_rule::should_open(now, self.closed_by_focus_loss_at, cursor, icon) {
            self.open_at(now, icon, cursor);
        }
    }

    /// A left click on the tray icon: true when it should toggle the main window. It closes an
    /// open panel instead, and is ignored right after a focus-loss close.
    pub(crate) fn allow_toggle(&mut self, now: Instant, icon: PxRect, cursor: PxPos) -> bool {
        if self.open {
            self.close(now, false);
            return false;
        }
        toggle_rule::should_open(now, self.closed_by_focus_loss_at, cursor, icon)
    }

    /// Work out the placement for this frame's size. The first result is what the viewport is
    /// created with; later changes (a drive row appears, the monitor's scale changes) set `moved`.
    fn layout(&mut self, size_pt: Vec2, zoom: f32, ppp: f32) {
        let fresh = Placed::compute(self.anchor, size_pt, zoom, ppp);
        match self.placed {
            None => {
                self.initial = Some(fresh);
                self.placed = Some(fresh);
            }
            Some(current) if !current.same_inputs(&fresh) => {
                self.placed = Some(fresh);
                self.moved = true;
            }
            Some(_) => {}
        }
    }

    /// Show `input` instead of the app's state until `until`. For shots.
    #[cfg(debug_assertions)]
    pub(crate) fn open_for_shot(&mut self, input: PanelInput, until: Instant) {
        self.open_at(Instant::now(), PxRect::default(), PxPos::default());
        self.anchor = None;
        self.shot = Some((input, until));
    }

    fn shot_input(&self) -> Option<PanelInput> {
        self.shot.as_ref().map(|(input, _)| input.clone())
    }

    /// Close a shot panel once its time is up, and leave embedded mode.
    fn expire_shot(&mut self, ctx: &egui::Context, now: Instant) {
        if self.shot.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.close(now, false);
            ctx.set_embed_viewports(false);
            ctx.request_repaint();
        }
    }
}

/// How often the open panel repaints for status and progress.
pub(crate) const REPAINT: Duration = Duration::from_millis(250);

/// Runs every frame, after Quick Fill and before the page, including while the main window is hidden.
pub(crate) fn frame(app: &mut SweepLoomApp, ctx: &egui::Context) {
    app.tray_panel.expire_shot(ctx, Instant::now());
    if app.tray_panel.is_open() {
        view::show(app, ctx);
    }
}
