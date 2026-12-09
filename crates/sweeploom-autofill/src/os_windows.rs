//! Windows window capture, elevation check and memory trimming.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, SetProcessWorkingSetSize,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

use crate::Window;

/// Owned process or token handle, closed on drop.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by the system and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32) -> Option<Handle> {
    // SAFETY: plain call with value arguments; a null result means failure.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!handle.is_null()).then_some(Handle(handle))
}

/// Raw handle of the current foreground window, 0 when there is none.
pub(crate) fn foreground_handle() -> isize {
    // SAFETY: no arguments; returns null when no window has focus.
    unsafe { GetForegroundWindow() as isize }
}

/// Capture the foreground window: handle, process id, exe name and title.
pub fn foreground() -> Option<Window> {
    let handle = foreground_handle();
    if handle == 0 {
        return None;
    }
    let pid = window_pid(handle);
    Some(Window {
        handle,
        pid,
        exe: image_name(pid).map(|p| file_name(&p)).unwrap_or_default(),
        title: window_title(handle),
    })
}

fn window_title(handle: isize) -> String {
    let mut title = [0u16; 512];
    // SAFETY: the buffer is writable for the stated number of units.
    let len = unsafe { GetWindowTextW(handle as HWND, title.as_mut_ptr(), title.len() as i32) };
    String::from_utf16_lossy(&title[..len.max(0) as usize])
}

fn window_pid(handle: isize) -> u32 {
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid out pointer; a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(handle as HWND, &mut pid) };
    pid
}

/// True while `handle` still belongs to process `pid` and, when `title` is
/// given, still shows exactly that title.
pub(crate) fn window_is(handle: isize, pid: u32, title: Option<&str>) -> bool {
    window_pid(handle) == pid && title.is_none_or(|title| window_title(handle) == title)
}

fn image_name(pid: u32) -> Option<String> {
    let process = open_process(pid)?;
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: `buf` is writable for `size` units; `size` is a valid in/out.
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut size) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..size as usize]))
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn token_elevated(process: HANDLE) -> Option<bool> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer; success hands us a handle.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = Handle(token);
    let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0u32;
    // SAFETY: `info` is a TOKEN_ELEVATION and the length passed matches it.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    (ok != 0).then_some(info.TokenIsElevated != 0)
}

/// True when the target process is elevated and this one is not. A target
/// whose token cannot be opened is treated as elevated.
pub fn elevated_mismatch(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    // SAFETY: returns the always-valid pseudo handle of this process.
    let me = unsafe { GetCurrentProcess() };
    if token_elevated(me).unwrap_or(false) {
        return false;
    }
    match open_process(pid) {
        Some(target) => token_elevated(target.0).unwrap_or(true),
        None => true,
    }
}

/// Ask Windows to page out this process' idle memory.
pub fn trim_memory() {
    // SAFETY: documented way to flush the working set; usize::MAX = "trim".
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_takes_the_last_component() {
        assert_eq!(
            file_name(r"C:\Program Files\Forti\FortiClient.exe"),
            "FortiClient.exe"
        );
        assert_eq!(file_name("a.exe"), "a.exe");
    }

    #[test]
    fn own_process_is_never_a_mismatch() {
        assert!(!elevated_mismatch(std::process::id()));
        assert!(!elevated_mismatch(0));
    }

    #[test]
    fn own_image_name_is_readable() {
        let name = image_name(std::process::id()).map(|p| file_name(&p));
        assert!(name.is_some_and(|n| n.to_lowercase().ends_with(".exe")));
    }

    #[test]
    fn trim_memory_does_not_crash() {
        trim_memory();
    }
}
