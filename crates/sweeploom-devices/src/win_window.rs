//! Windows: the `sweeploom-devices` thread and its hidden top-level window.
//!
//! The window is a `WS_POPUP` of size 0 x 0 with `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` and is
//! never shown, so it has no taskbar entry and no Alt+Tab entry, yet (unlike a message-only
//! window) it receives the broadcast `WM_DEVICECHANGE` that card-reader media pulls use.
//! `GetMessageW` blocks, so the cost while idle is zero.

use std::io;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
    PostMessageW, PostQuitMessage, TranslateMessage, UnregisterClassW, WM_CLOSE, WM_DESTROY,
    WM_DEVICECHANGE, WM_POWERBROADCAST, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::win_notify;
use crate::win_state::{self, Sink, Wanted, dispatch};
use crate::win_volume::wide;
use crate::{DeviceEvent, Registrations, parse};

const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
/// `WM_APP + 1`: the wanted set of handle registrations changed.
const WM_HANDLES: u32 = 0x8001;
const CLASS: &str = "SweepLoomDeviceEvents";
const ERROR_CLASS_EXISTS: i32 = 1410;
const MAX_MESSAGE: usize = 64 * 1024;

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// `WNDCLASSEXW`, declared here because the `windows-sys` definition needs the GDI feature
/// (for `HBRUSH`), which this crate does not enable.
#[repr(C)]
struct WndClassEx {
    size: u32,
    style: u32,
    proc_: Option<WndProc>,
    class_extra: i32,
    window_extra: i32,
    instance: *mut std::ffi::c_void,
    icon: *mut std::ffi::c_void,
    cursor: *mut std::ffi::c_void,
    background: *mut std::ffi::c_void,
    menu: *const u16,
    class: *const u16,
    small_icon: *mut std::ffi::c_void,
}

#[link(name = "user32")]
unsafe extern "system" {
    #[link_name = "RegisterClassExW"]
    fn register_class_ex(class: *const WndClassEx) -> u16;
}

/// The thread, its window and the wanted handle set.
pub(crate) struct Window {
    hwnd: Arc<AtomicIsize>,
    wanted: Wanted,
    thread: Option<JoinHandle<()>>,
    done: Registrations,
}

impl Window {
    /// Start the thread and wait until the window exists (or failed to).
    pub(crate) fn start(sink: Box<dyn Fn(DeviceEvent) + Send + Sync>) -> io::Result<Self> {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let wanted: Wanted = Arc::default();
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
        let (shared, shared_wanted) = (Arc::clone(&hwnd), Arc::clone(&wanted));
        let thread = std::thread::Builder::new()
            .name("sweeploom-devices".to_owned())
            .spawn(move || run(Arc::from(sink), shared, shared_wanted, &ready_tx))?;
        let done = ready_rx
            .recv()
            .map_err(|_| io::Error::other("the device window thread ended early"))??;
        Ok(Self {
            hwnd,
            wanted,
            thread: Some(thread),
            done,
        })
    }

    /// Replace the set of volumes with their own handle registration.
    pub(crate) fn watch_handles(&self, guids: Vec<String>) {
        *self.wanted.lock().unwrap_or_else(PoisonError::into_inner) = guids;
        post(self.hwnd.load(Ordering::SeqCst), WM_HANDLES);
    }

    pub(crate) fn registrations(&self) -> Registrations {
        self.done
    }

    #[cfg(test)]
    pub(crate) fn hwnd(&self) -> isize {
        self.hwnd.load(Ordering::SeqCst)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        post(self.hwnd.load(Ordering::SeqCst), WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn post(hwnd: isize, message: u32) {
    if hwnd != 0 {
        // SAFETY: posting to a window handle is safe even if the window is gone; the call
        // then fails and nothing happens.
        unsafe { PostMessageW(hwnd as HWND, message, 0, 0) };
    }
}

fn run(
    sink: Sink,
    shared: Arc<AtomicIsize>,
    wanted: Wanted,
    ready: &crossbeam_channel::Sender<io::Result<Registrations>>,
) {
    let hwnd = match create_window() {
        Ok(hwnd) => hwnd,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let (live, done) = win_notify::register_all(hwnd);
    win_state::install(sink, wanted, live);
    shared.store(hwnd as isize, Ordering::SeqCst);
    let _ = ready.send(Ok(done));
    // SAFETY: `msg` is zero-initialised plain data; the loop runs on the thread that owns
    // the window and ends when `WM_DESTROY` posts the quit message.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
        UnregisterClassW(wide(CLASS).as_ptr(), GetModuleHandleW(null()));
    }
    win_state::remove();
}

fn create_window() -> io::Result<HWND> {
    let class = wide(CLASS);
    // SAFETY: the class and title buffers outlive the calls; the window procedure is a
    // valid `extern "system"` function; the parent is null (a top-level window).
    unsafe {
        let instance = GetModuleHandleW(null());
        let wc = WndClassEx {
            size: size_of::<WndClassEx>() as u32,
            style: 0,
            proc_: Some(wndproc),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            class: class.as_ptr(),
            small_icon: null_mut(),
        };
        if register_class_ex(&raw const wc) == 0
            && io::Error::last_os_error().raw_os_error() != Some(ERROR_CLASS_EXISTS)
        {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("SweepLoom device events").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(hwnd)
    }
}

/// Copy the buffer behind `lparam` (its first dword is its size).
fn message_bytes(lparam: LPARAM) -> Vec<u8> {
    if lparam == 0 {
        return Vec::new();
    }
    let ptr = lparam as *const u8;
    // SAFETY: for the messages that call this, `lparam` points at a `DEV_BROADCAST_*`
    // struct that is valid for the whole message; its size is read first (12 bytes is the
    // smallest header) and capped.
    unsafe {
        let size = (ptr.cast::<u32>().read_unaligned() as usize).clamp(12, MAX_MESSAGE);
        std::slice::from_raw_parts(ptr, size).to_vec()
    }
}

/// `POWERBROADCAST_SETTING` has no size field: GUID (16), data length (4), data.
fn message_bytes_power(lparam: LPARAM) -> Vec<u8> {
    if lparam == 0 {
        return Vec::new();
    }
    let ptr = lparam as *const u8;
    // SAFETY: for `PBT_POWERSETTINGCHANGE`, `lparam` points at a `POWERBROADCAST_SETTING`
    // valid for the message; the data length is read before the data is copied and capped.
    unsafe {
        let len = (ptr.add(16).cast::<u32>().read_unaligned() as usize).min(MAX_MESSAGE);
        std::slice::from_raw_parts(ptr, 20 + len).to_vec()
    }
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_DEVICECHANGE => {
            let wp = wparam as u32;
            let carries_data = (0x8000..=0x8006).contains(&wp);
            let bytes = if carries_data {
                message_bytes(lparam)
            } else {
                Vec::new()
            };
            dispatch(|state| win_state::device_change(state, hwnd, wp, &bytes));
            1
        }
        WM_POWERBROADCAST => {
            let wp = wparam as u32;
            let bytes = if wp == 0x8013 {
                message_bytes_power(lparam)
            } else {
                Vec::new()
            };
            dispatch(|_| parse::power_event(wp, &bytes).into_iter().collect());
            1
        }
        WM_WTSSESSION_CHANGE => {
            dispatch(|_| parse::session_event(wparam as u32).into_iter().collect());
            0
        }
        WM_HANDLES => {
            dispatch(|state| {
                win_state::sync_handles(state, hwnd);
                Vec::new()
            });
            0
        }
        WM_CLOSE => {
            // SAFETY: destroying our own window from its own thread.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            win_state::shutdown(hwnd);
            // SAFETY: ends the message loop of this thread.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: the default procedure accepts exactly the arguments we were given.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}
