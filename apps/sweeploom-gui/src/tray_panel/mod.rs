//! The tray panel: a borderless always-on-top viewport on the tray's monitor. Frozen signatures
//! (Vault P0). Owner: package C.
//!
//! **Stub.** Nothing opens until C lands.
#![allow(dead_code)]

use eframe::egui;

use crate::app::SweepLoomApp;

/// Open state, anchor and focus bookkeeping of the panel.
#[derive(Debug, Default)]
pub(crate) struct TrayPanel {
    open: bool,
}

impl TrayPanel {
    /// The panel is showing.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }
}

/// Runs every frame, after Quick Fill and before the page, including while the main window is hidden.
pub(crate) fn frame(_app: &mut SweepLoomApp, _ctx: &egui::Context) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_starts_closed() {
        assert!(!TrayPanel::default().is_open());
    }
}
