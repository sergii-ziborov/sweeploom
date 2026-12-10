//! The main window's native handle, for capture exclusion and as the owner of dialogs.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The HWND on Windows; `None` elsewhere or before the window exists.
pub(crate) fn hwnd_of(frame: &eframe::Frame) -> Option<isize> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}
