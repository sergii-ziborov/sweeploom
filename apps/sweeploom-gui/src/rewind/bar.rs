//! The timeline bar (package R2). Until it lands the bar never shows outside
//! a made-up timeline, so the page keeps its old margins.

use eframe::egui;

use crate::app::SweepLoomApp;

/// R2 flips this when the bar paints something.
pub(super) const READY: bool = false;

/// Paint the bar into `ui`, which is `BAR_H` tall.
pub(crate) fn bar(_ui: &mut egui::Ui, _app: &mut SweepLoomApp) {}
