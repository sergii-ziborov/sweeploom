//! Health tab: temperature, wear, counters, TRIM and optimize state. Owner: D3.
//!
//! **Stub.** One caption until D3 lands.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::widgets;

pub(super) fn ui(_app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::caption(ui, "Temperature, wear and errors.");
}
