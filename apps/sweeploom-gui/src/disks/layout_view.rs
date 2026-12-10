//! Layout tab: the physical cluster map. Owner: D3.
//!
//! **Stub.** One caption until D3 lands.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::widgets;

pub(super) fn ui(_app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::caption(ui, "Physical layout of files on a volume.");
}
