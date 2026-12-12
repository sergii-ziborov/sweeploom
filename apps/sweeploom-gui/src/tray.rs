//! Optional desktop tray. Unsupported platforms return `None`.
//!
//! On Windows the default style opens the themed tray panel on a right click and shows no native
//! menu; the Classic style (and macOS) attaches the native menu built in `tray_menu.rs`.

use crate::nav::Dest;
use crate::tray_panel::{PxPos, PxRect};

#[path = "tray_menu.rs"]
pub(crate) mod menu;

/// Commands from the tray menu, the panel or the icon. Only Windows and macOS build a tray.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub enum TrayCommand {
    /// Show the main window.
    Show,
    /// Hide the main window; keep the process.
    Hide,
    /// Flip visibility.
    Toggle,
    /// Show and jump to a screen.
    Open(Dest),
    /// Open the tray panel next to the icon.
    Panel {
        /// The tray icon's rectangle, in physical pixels.
        icon: PxRect,
        /// The pointer when it was clicked.
        cursor: PxPos,
    },
    /// Lock the vault.
    Lock,
    /// Open the vault screen to unlock or set it up.
    Unlock,
    /// Open the Quick Fill picker in copy mode.
    QuickFill,
    /// Sync every connected drive.
    SyncAll,
    /// Sync one drive (its id in `drive-sync.json`).
    SyncDrive(String),
    /// Quit the process.
    Quit,
}

/// True when a tray icon can be created on this OS.
#[must_use]
pub const fn is_supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

/// Remembers the last tooltip written, so an unchanged text is never written again (D.5).
#[derive(Debug, Default)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub struct TipCache {
    last: Option<String>,
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
impl TipCache {
    /// True when `text` differs from the last one, and remembers it.
    pub fn changed(&mut self, text: &str) -> bool {
        if self.last.as_deref() == Some(text) {
            return false;
        }
        self.last = Some(text.to_owned());
        true
    }
}

/// What a click on the icon asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
enum Click {
    /// Left button released, or a left double click.
    Toggle,
    /// Right button released with the panel style: open the panel.
    Panel,
}

/// Classify a mouse event on the icon. A right click only matters in Panel style; Classic lets the
/// OS show the native menu.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn classify(left: bool, released: bool, double: bool, panel_style: bool) -> Option<Click> {
    match (left, released || double) {
        (true, true) => Some(Click::Toggle),
        (false, true) if panel_style && !double => Some(Click::Panel),
        _ => None,
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[path = "tray_native.rs"]
mod native;

#[cfg(any(windows, target_os = "macos"))]
pub use native::{
    TrayIconHandle, create, install_wake, last_click, poll, set_meter, set_tooltip, sync_menu,
};

#[cfg(not(any(windows, target_os = "macos")))]
#[path = "tray_other.rs"]
mod other;

#[cfg(not(any(windows, target_os = "macos")))]
pub use other::{
    TrayIconHandle, create, install_wake, last_click, poll, set_meter, set_tooltip, sync_menu,
};

#[cfg(test)]
mod tests {
    use super::{Click, TipCache, classify};

    #[test]
    fn a_left_release_or_double_click_toggles() {
        assert_eq!(classify(true, true, false, true), Some(Click::Toggle));
        assert_eq!(classify(true, false, true, true), Some(Click::Toggle));
        assert_eq!(classify(true, false, false, true), None);
    }

    #[test]
    fn a_right_release_opens_the_panel_only_in_panel_style() {
        assert_eq!(classify(false, true, false, true), Some(Click::Panel));
        assert_eq!(classify(false, true, false, false), None);
        assert_eq!(classify(false, false, false, true), None);
        assert_eq!(classify(false, false, true, true), None);
    }

    #[test]
    fn an_unchanged_tooltip_is_not_written_twice() {
        let mut cache = TipCache::default();
        assert!(cache.changed("SweepLoom"));
        assert!(!cache.changed("SweepLoom"));
        assert!(cache.changed("SweepLoom · Vault locked"));
    }
}
