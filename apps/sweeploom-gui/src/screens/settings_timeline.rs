//! Settings > Appearance > Timeline (package R2). The prefs it edits
//! (`prefs.rewind`) are defined and honored already; this pane only draws them.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::widgets::fit::Tier;

/// The Timeline card, drawn after Power.
pub(super) fn pane(_app: &mut SweepLoomApp, _ui: &mut egui::Ui, _tier: Tier) {}
