//! Monitor geometry for the tray panel: the work area and DPI scale under a point.
//!
//! Needs the `ui` feature on Windows. Elsewhere `at` returns `None`.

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

/// The monitor under the point `(x, y)` in physical pixels (the nearest one when the point is
/// outside every monitor).
#[must_use]
pub fn at(x: i32, y: i32) -> Option<Monitor> {
    imp::at(x, y)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    use super::Monitor;
    use crate::PxRect;

    const NO_RECT: RECT = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    fn px(rect: RECT) -> PxRect {
        PxRect {
            x: rect.left,
            y: rect.top,
            w: rect.right - rect.left,
            h: rect.bottom - rect.top,
        }
    }

    pub(super) fn at(x: i32, y: i32) -> Option<Monitor> {
        // SAFETY: `MonitorFromPoint` takes the point by value and never fails with
        // `MONITOR_DEFAULTTONEAREST` while a monitor exists; a null result is handled below.
        let handle = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        if handle.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            rcMonitor: NO_RECT,
            rcWork: NO_RECT,
            dwFlags: 0,
        };
        // SAFETY: `info` is a valid `MONITORINFO` with `cbSize` set, as the call requires.
        if unsafe { GetMonitorInfoW(handle, &raw mut info) } == 0 {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96_u32, 96_u32);
        // SAFETY: both out-pointers are valid; on failure they keep the 96 dpi defaults.
        let status =
            unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
        let scale = if status >= 0 && dpi_x > 0 {
            dpi_x as f32 / 96.0
        } else {
            1.0
        };
        Some(Monitor {
            full: px(info.rcMonitor),
            work: px(info.rcWork),
            scale,
        })
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    use super::Monitor;

    pub(super) fn at(_x: i32, _y: i32) -> Option<Monitor> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitor_has_a_positive_size_and_scale_when_one_exists() {
        // A headless machine may have no monitor: nothing to check then.
        if let Some(monitor) = at(0, 0) {
            assert!(monitor.full.w > 0 && monitor.full.h > 0);
            assert!(monitor.work.w > 0 && monitor.work.h > 0);
            assert!(monitor.scale >= 0.5);
        }
    }
}
