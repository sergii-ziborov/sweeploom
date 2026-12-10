//! Monitor geometry for the tray panel. Owner: C.
//!
//! **Stub.**

use crate::PxRect;

/// One monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// The whole monitor.
    pub full: PxRect,
    /// The work area (without the taskbar).
    pub work: PxRect,
    /// DPI scale, 1.0 at 96 dpi.
    pub scale: f32,
}

/// The monitor under the point `(x, y)` in physical pixels.
#[must_use]
pub fn at(_x: i32, _y: i32) -> Option<Monitor> {
    None
}
