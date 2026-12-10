//! Settings › Vault. Owner: package A3.
//!
//! **Stub.** Locking, unlock and clipboard settings land with A3 (budgets in E.1 of the spec).

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::widgets;
use crate::widgets::fit::Tier;

/// The Vault settings page.
pub(crate) fn settings_vault(_app: &mut SweepLoomApp, ui: &mut egui::Ui, _tier: Tier) {
    widgets::caption(ui, "Vault settings.");
}
