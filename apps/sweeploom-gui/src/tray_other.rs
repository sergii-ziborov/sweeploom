//! No tray on this OS: every call does nothing.

use super::TrayCommand;
use super::menu::MenuShape;
use crate::prefs::TrayStyle;
use crate::tray_panel::{PxPos, PxRect};

/// Placeholder when the OS has no tray backend.
pub struct TrayIconHandle;

/// Always `None` on this OS.
pub fn create() -> Option<TrayIconHandle> {
    None
}

/// No events.
pub fn poll() -> Option<TrayCommand> {
    None
}

/// No clicks.
pub fn last_click() -> Option<(PxRect, PxPos)> {
    None
}

/// No menu on this OS.
pub fn sync_menu(_tray: &mut TrayIconHandle, _style: TrayStyle, _shape: &MenuShape) {}

/// No-op.
pub fn install_wake(_ctx: eframe::egui::Context) {}

/// No menu bar text on this OS.
pub fn set_meter(_tray: &TrayIconHandle, _title: &str) {}

/// No tray on this OS.
pub fn set_tooltip(_tray: &TrayIconHandle, _text: &str) {}
