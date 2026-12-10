//! Window helpers for the tray panel. Owner: C.
//!
//! **Stub.**

use crate::PxRect;

/// The top-level window of this process whose title is `title`.
#[must_use]
pub fn find_own(_title: &str) -> Option<isize> {
    None
}

/// Move a popup to `rect` without activating it.
#[must_use]
pub fn place_popup(_hwnd: isize, _rect: PxRect) -> bool {
    false
}

/// Round the corners of a window (Windows 11).
pub fn round_corners(_hwnd: isize) {}

/// Bring a window to the front.
#[must_use]
pub fn to_front(_hwnd: isize) -> bool {
    false
}
