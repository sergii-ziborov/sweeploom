//! Session Overview body for the Inspector modal. Owned by the Inspector package.
#![allow(dead_code)]

use eframe::egui;
use sweeploom_core::SessionId;

use crate::app::SweepLoomApp;

/// Draw the session Overview. Not data-in: it reuses pieces that take the app.
pub(crate) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, id: SessionId) {
    let label = app
        .sessions
        .iter()
        .find(|session| session.id == id)
        .map_or("Session ended", |session| session.label());
    ui.label(label);
}
