//! The only place Drive Sync names a scroll area: a list or a text box that scrolls inside its own
//! block (a trailing list, a modal list or the excludes box), never the page.

use eframe::egui;

/// A vertical scroll area inside the current block. `max_height` caps it; `shrink` is egui's
/// `auto_shrink` (`[false, false]` fills the block).
pub(super) fn boxed<R>(
    ui: &mut egui::Ui,
    salt: &str,
    max_height: Option<f32>,
    shrink: [bool; 2],
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let mut area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink(shrink);
    if let Some(height) = max_height {
        area = area.max_height(height);
    }
    area.show(ui, add).inner
}
