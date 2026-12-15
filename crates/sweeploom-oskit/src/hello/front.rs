//! Window helpers for the Hello prompt: bring our window forward and chase the prompt. Owner: A2.
//! Windows with feature `ui` only.

use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{RecvTimeoutError, Sender};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WS_EX_TOOLWINDOW,
};

/// Window class of the Windows Hello prompt host.
pub(super) const PROMPT_CLASS: &str = "Credential Dialog Xaml Host";
const POLL: Duration = Duration::from_millis(200);
const POLLS: u32 = 25;

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Our main window: the first visible, unowned, non-tool top-level window of this process.
unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
    let mut pid = 0u32;
    // SAFETY: `hwnd` comes from EnumWindows; `pid` is a valid out-pointer.
    let (visible, owner, style) = unsafe {
        GetWindowThreadProcessId(hwnd, &raw mut pid);
        (
            IsWindowVisible(hwnd) != 0,
            GetWindow(hwnd, GW_OWNER),
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
        )
    };
    if pid == std::process::id() && visible && owner.is_null() && style & WS_EX_TOOLWINDOW == 0 {
        // SAFETY: `lparam` is the address of the `HWND` slot `own_window` passed in.
        unsafe { *(lparam as *mut HWND) = hwnd };
        return 0;
    }
    1
}

pub(super) fn own_window() -> Option<HWND> {
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback only writes through the pointer, and `found` outlives the call.
    unsafe { EnumWindows(Some(visit), &raw mut found as LPARAM) };
    (!found.is_null()).then_some(found)
}

/// Restore and focus the SweepLoom window so the prompt opens in front of it. Best effort.
pub(super) fn bring_own_window_front() {
    let Some(hwnd) = own_window() else { return };
    // SAFETY: `hwnd` was just enumerated; the calls ignore stale handles.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

/// Try once to put the Hello prompt in front. True when it was found and focused.
pub(super) fn chase_prompt() -> bool {
    let class = wide(PROMPT_CLASS);
    // SAFETY: `class` is NUL-terminated and outlives the call.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    // SAFETY: a null or stale handle just makes the call return 0.
    !hwnd.is_null() && unsafe { SetForegroundWindow(hwnd) } != 0
}

/// Polls for the prompt on its own thread until dropped, for at most five seconds.
pub(super) struct Watch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

pub(super) fn watch_prompt() -> Watch {
    let (stop, signal) = crossbeam_channel::bounded::<()>(0);
    let thread = std::thread::Builder::new()
        .name("sweeploom-hello-front".into())
        .spawn(move || {
            for _ in 0..POLLS {
                match signal.recv_timeout(POLL) {
                    Err(RecvTimeoutError::Timeout) => {
                        if chase_prompt() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        })
        .ok();
    Watch {
        stop: Some(stop),
        thread,
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_class_is_nul_terminated_utf16() {
        let class = wide(PROMPT_CLASS);
        assert_eq!(class.last(), Some(&0));
        assert_eq!(class.len(), PROMPT_CLASS.len() + 1);
    }

    #[test]
    fn chasing_a_prompt_that_is_not_open_finds_nothing() {
        assert!(!chase_prompt());
    }

    #[test]
    fn dropping_a_watch_stops_its_thread_at_once() {
        let started = std::time::Instant::now();
        drop(watch_prompt());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
