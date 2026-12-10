//! Keyboard state. Owner: A2.

/// Caps Lock is on. `None` when the state is not known (off Windows, or without the `ui` feature).
#[must_use]
pub fn caps_lock() -> Option<bool> {
    imp::caps_lock()
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};

    pub(super) fn caps_lock() -> Option<bool> {
        // SAFETY: `GetKeyState` takes a plain key code and reads the thread's key-state table.
        // The low bit of the result is the toggle state.
        let state = unsafe { GetKeyState(i32::from(VK_CAPITAL)) };
        Some(state & 1 != 0)
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    pub(super) fn caps_lock() -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_is_known_exactly_where_it_can_be_read() {
        let known = caps_lock().is_some();
        assert_eq!(known, cfg!(all(windows, feature = "ui")));
    }
}
