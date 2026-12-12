//! Exclude a window from screen capture (`SetWindowDisplayAffinity`). Owner: A2.
//!
//! Windows 10 2004 and later hide the window from every capture API (it is transparent in a
//! recording). Older builds only support `WDA_MONITOR`, which shows the window black. Elsewhere
//! (and without the `ui` feature) nothing is changed.

/// Turn capture exclusion on or off for `hwnd`. False when it could not be changed.
#[must_use]
pub fn exclude(hwnd: isize, on: bool) -> bool {
    imp::exclude(hwnd, on)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
    };

    pub(super) fn exclude(hwnd: isize, on: bool) -> bool {
        if hwnd == 0 {
            return false;
        }
        let window = hwnd as HWND;
        // SAFETY: a stale or foreign handle just makes the call return 0; no memory is passed.
        unsafe {
            if on {
                SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) != 0
                    || SetWindowDisplayAffinity(window, WDA_MONITOR) != 0
            } else {
                SetWindowDisplayAffinity(window, WDA_NONE) != 0
            }
        }
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    pub(super) fn exclude(_hwnd: isize, _on: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_window_means_no_change() {
        assert!(!exclude(0, true));
        assert!(!exclude(0, false));
    }

    #[cfg(not(all(windows, feature = "ui")))]
    #[test]
    fn without_the_ui_feature_or_off_windows_nothing_changes() {
        assert!(!exclude(1, true));
        assert!(!exclude(1, false));
    }

    #[cfg(all(windows, feature = "ui"))]
    #[test]
    fn a_hidden_window_of_ours_can_be_excluded_and_restored() {
        use std::ptr::null_mut;

        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, WS_POPUP,
        };

        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: creates a never-shown popup window of a system class owned by this thread, and
        // destroys it at the end; every pointer argument is null or a live NUL-terminated string.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                8,
                8,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!hwnd.is_null(), "the test window was not created");
            let handle = hwnd as isize;
            let mut affinity = 0u32;
            if exclude(handle, true) {
                assert_ne!(GetWindowDisplayAffinity(hwnd, &raw mut affinity), 0);
                assert_ne!(affinity, 0, "excluded window reports an affinity");
            }
            assert!(exclude(handle, false));
            assert_ne!(GetWindowDisplayAffinity(hwnd, &raw mut affinity), 0);
            assert_eq!(affinity, 0, "restored window reports no affinity");
            DestroyWindow(hwnd);
        }
    }
}
