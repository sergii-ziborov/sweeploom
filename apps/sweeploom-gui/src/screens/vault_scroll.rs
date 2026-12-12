//! The one place the Vault names a scroll area: the trailing lists (items, fields, the edit form and
//! the restore candidates). The layout test that bans page-level scrolling lists this file only.

use eframe::egui;

/// A vertical list of at most `height` that fills its width. Callers chain `show` or `show_rows`.
pub(super) fn list(salt: &'static str, height: f32) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .max_height(height)
}
