//! Timeline keys (package R2): Left, Right, Shift+Left, Shift+Right,
//! Shift+Home, Shift+End, Esc and Space.

use eframe::egui;

use crate::app::SweepLoomApp;

/// Consume the timeline keys. Runs before the page draws, so no table sees them first.
pub(crate) fn keys(_ctx: &egui::Context, _app: &mut SweepLoomApp) {}
