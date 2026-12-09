//! Quick Fill: capture the foreground window and auto-type a login into it.
//!
//! Windows only for now. Elsewhere every capture returns `None` and typing
//! returns [`FillError::Unsupported`].

mod matching;
mod sequence;
mod types;

#[cfg(not(windows))]
mod os_other;
#[cfg(windows)]
mod os_windows;
#[cfg(windows)]
mod type_windows;

pub use matching::{Target, is_browser, match_score, suggest_rule};
#[cfg(not(windows))]
pub use os_other::{elevated_mismatch, fill, foreground, trim_memory};
#[cfg(windows)]
pub use os_windows::{elevated_mismatch, foreground, trim_memory};
pub use sequence::{DEFAULT_SEQUENCE, Step, parse_sequence};
#[cfg(windows)]
pub use type_windows::fill;
pub use types::{FillError, FillRequest, Window};

/// Whether typing into other windows works on this operating system.
pub fn is_supported() -> bool {
    cfg!(windows)
}
