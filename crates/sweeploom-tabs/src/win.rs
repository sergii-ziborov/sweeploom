//! Windows: top-level window titles through `EnumWindows`.

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible,
};
use windows_sys::core::BOOL;

use super::{OpenWindow, Support, TabRead, Target, is_private_title};

/// Most browser windows whose tab strip is read in one pass.
const MAX_TAB_WINDOWS: usize = 12;

/// Hidden helper windows that show up as visible and titled.
const NOISE: &[&str] = &["Default IME", "MSCTFIME UI", "GDI+ Window"];

struct Raw {
    pid: u32,
    hwnd: isize,
    title: String,
}

pub(crate) fn support() -> Support {
    Support {
        windows: true,
        tabs: true,
        reason: "",
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `Vec<Raw>` that `all` passed and keeps alive for
    // the whole `EnumWindows` call, on this thread.
    let list = unsafe { &mut *(lparam as *mut Vec<Raw>) };
    // SAFETY: plain queries on a handle `EnumWindows` just gave us.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let length = GetWindowTextLengthW(hwnd);
        if length <= 0 {
            return 1;
        }
        let mut buffer = vec![0_u16; length as usize + 1];
        let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buffer[..copied as usize]);
        let mut pid = 0_u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        list.push(Raw {
            pid,
            hwnd: hwnd as isize,
            title,
        });
    }
    1
}

fn all() -> Vec<Raw> {
    let mut list: Vec<Raw> = Vec::new();
    // SAFETY: the callback only runs inside this call and `list` outlives it.
    unsafe {
        EnumWindows(Some(collect), &mut list as *mut Vec<Raw> as LPARAM);
    }
    list.retain(|raw| !NOISE.contains(&raw.title.as_str()));
    list
}

fn class_of(hwnd: isize) -> String {
    let mut buffer = [0_u16; 64];
    // SAFETY: the buffer is 64 units long and that is the size passed.
    let length = unsafe { GetClassNameW(hwnd as HWND, buffer.as_mut_ptr(), 64) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Visible, titled top-level windows of `pids`.
pub(crate) fn windows(pids: &[u32]) -> Vec<OpenWindow> {
    all()
        .into_iter()
        .filter(|raw| pids.contains(&raw.pid))
        .map(|raw| OpenWindow {
            pid: raw.pid,
            title: raw.title,
            private: false,
        })
        .collect()
}

/// Browser windows (Chromium and Firefox window classes) that are not private.
pub(crate) fn tab_windows(pids: &[u32]) -> Vec<Target> {
    all()
        .into_iter()
        .filter(|raw| pids.contains(&raw.pid) && !is_private_title(&raw.title))
        .filter(|raw| {
            let class = class_of(raw.hwnd);
            class.starts_with("Chrome_WidgetWin") || class == "MozillaWindowClass"
        })
        .take(MAX_TAB_WINDOWS)
        .map(|raw| Target {
            pid: raw.pid,
            hwnd: raw.hwnd,
            title: raw.title,
        })
        .collect()
}

pub(crate) fn tabs(targets: &[Target]) -> TabRead {
    super::uia::read(targets)
}
