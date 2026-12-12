//! Window helpers for the tray panel: find our own window, place a popup in physical pixels,
//! round its corners (Windows 11) and bring it to the front.
//!
//! Needs the `ui` feature on Windows. Everywhere else every function reports "nothing done".

use crate::PxRect;

/// The visible top-level window of this process whose title is exactly `title`.
///
/// eframe gives a window handle only for the root viewport, so the tray panel finds its own
/// window by pid and title. `None` when there is no such window (yet).
#[must_use]
pub fn find_own(title: &str) -> Option<isize> {
    imp::find_own(title)
}

/// Move a popup to `rect` (physical pixels) without activating it, keeping it on top.
#[must_use]
pub fn place_popup(hwnd: isize, rect: PxRect) -> bool {
    imp::place_popup(hwnd, rect)
}

/// Round the corners of a window. A no-op before Windows 11, which ignores the preference.
pub fn round_corners(hwnd: isize) {
    imp::round_corners(hwnd);
}

/// Bring a window to the front. The tray click gave this process the right to do that.
#[must_use]
pub fn to_front(hwnd: isize) -> bool {
    imp::to_front(hwnd)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible,
        SWP_NOACTIVATE, SetForegroundWindow, SetWindowPos,
    };

    use crate::PxRect;

    struct Search {
        title: Vec<u16>,
        pid: u32,
        found: isize,
    }

    /// Called by `EnumWindows` for each top-level window; returns 0 to stop the walk.
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` is the address of the `Search` that `find_own` keeps alive for the
        // whole (synchronous) `EnumWindows` call, and nothing else touches it meanwhile.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0_u32;
        // SAFETY: `hwnd` comes from the enumeration and `pid` is a valid out-pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
        // SAFETY: plain query on a window handle supplied by the enumeration.
        if pid != search.pid || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut buffer = vec![0_u16; search.title.len() + 2];
        // SAFETY: `buffer` is writable for the `len` UTF-16 units we pass.
        let got = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        if got > 0 && buffer[..got as usize] == search.title[..] {
            search.found = hwnd as isize;
            return 0;
        }
        1
    }

    pub(super) fn find_own(title: &str) -> Option<isize> {
        let mut search = Search {
            title: title.encode_utf16().collect(),
            pid: std::process::id(),
            found: 0,
        };
        // SAFETY: `each` matches the `WNDENUMPROC` signature, and `search` outlives the call
        // (EnumWindows is synchronous) and is only reached through the `lparam` below.
        unsafe { EnumWindows(Some(each), &raw mut search as LPARAM) };
        (search.found != 0).then_some(search.found)
    }

    fn handle(hwnd: isize) -> HWND {
        hwnd as *mut c_void
    }

    pub(super) fn place_popup(hwnd: isize, rect: PxRect) -> bool {
        if hwnd == 0 {
            return false;
        }
        // SAFETY: `SetWindowPos` validates the handle itself and fails on a bad one.
        unsafe {
            SetWindowPos(
                handle(hwnd),
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOACTIVATE,
            ) != 0
        }
    }

    pub(super) fn round_corners(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        let preference: i32 = DWMWCP_ROUND;
        // SAFETY: the attribute value is a live `i32` of the size we pass; the call validates
        // the handle and fails harmlessly on Windows 10, which has no such attribute.
        unsafe {
            DwmSetWindowAttribute(
                handle(hwnd),
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const preference).cast(),
                size_of::<i32>() as u32,
            );
        }
    }

    pub(super) fn to_front(hwnd: isize) -> bool {
        // SAFETY: `SetForegroundWindow` validates the handle itself.
        hwnd != 0 && unsafe { SetForegroundWindow(handle(hwnd)) } != 0
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    use crate::PxRect;

    pub(super) fn find_own(_title: &str) -> Option<isize> {
        None
    }

    pub(super) fn place_popup(_hwnd: isize, _rect: PxRect) -> bool {
        false
    }

    pub(super) fn round_corners(_hwnd: isize) {}

    pub(super) fn to_front(_hwnd: isize) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_nobody_has_finds_nothing() {
        assert_eq!(find_own("sweeploom-test-no-such-window-title"), None);
    }

    #[test]
    fn a_null_handle_is_refused_without_touching_the_os() {
        let rect = PxRect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        assert!(!place_popup(0, rect));
        assert!(!to_front(0));
        round_corners(0);
    }
}
