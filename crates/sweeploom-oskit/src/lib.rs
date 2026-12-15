//! Small OS bridges for SweepLoom.
//!
//! * [`dpapi`] (default feature): seal and open bytes for the current Windows user.
//! * [`hello`], [`picker`], [`capture`], [`keys`], [`window`], [`monitor`] (feature `ui`):
//!   Windows Hello, the folder picker, capture exclusion, Caps Lock, popup placement.
//! * [`pipe`] (feature `pipe`): a local named pipe for JSON lines and process identity checks.
//! * [`known_folder`] (feature `pipe`): the Roaming `AppData` folder from the shell, not the
//!   environment.
//!
//! Everything has a stub for other platforms that returns `Unsupported`, `None` or `false`.

pub mod capture;
pub mod dpapi;
pub mod hello;
pub mod keys;
#[cfg(feature = "pipe")]
pub mod known_folder;
pub mod monitor;
pub mod picker;
#[cfg(feature = "pipe")]
pub mod pipe;
pub mod window;

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}
