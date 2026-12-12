//! Windows: the notification registrations of the hidden window.
//!
//! One registration for the volume interface class, one for session changes, one for
//! suspend/resume, one for the console display state, and one access-0 handle registration per
//! armed volume. Each `register_*` returns `None` when Windows refuses; the caller carries on.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Ioctl::GUID_DEVINTERFACE_VOLUME;
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, RegisterSuspendResumeNotification,
    UnregisterPowerSettingNotification, UnregisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DBT_DEVTYP_DEVICEINTERFACE, DBT_DEVTYP_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W,
    DEV_BROADCAST_HANDLE, DEVICE_NOTIFY_WINDOW_HANDLE, RegisterDeviceNotificationW,
    UnregisterDeviceNotification,
};

use crate::{Registrations, parse, win_volume};

/// `NOTIFY_FOR_THIS_SESSION`.
const FOR_THIS_SESSION: u32 = 0;

/// A registered notification handle, kept as an address so it can sit in plain state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Notify(pub usize);

/// One per-volume handle registration. Dropping the file closes the handle.
pub(crate) struct HandleReg {
    pub(crate) file: File,
    pub(crate) notify: Notify,
}

/// Everything registered on the window, to undo on close.
#[derive(Default)]
pub(crate) struct Live {
    interface: Option<Notify>,
    session: bool,
    suspend: Option<Notify>,
    display: Option<Notify>,
}

pub(crate) fn register_all(hwnd: HWND) -> (Live, Registrations) {
    let mut live = Live::default();
    // SAFETY: the filter is a fully initialised `DEV_BROADCAST_DEVICEINTERFACE_W` that lives
    // for the call; `hwnd` is our window; the flag says the recipient is a window handle.
    let interface = unsafe {
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
            dbcc_reserved: 0,
            dbcc_classguid: GUID_DEVINTERFACE_VOLUME,
            dbcc_name: [0],
        };
        RegisterDeviceNotificationW(
            hwnd,
            (&raw const filter).cast::<c_void>(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };
    live.interface = (!interface.is_null()).then_some(Notify(interface as usize));
    // SAFETY: `hwnd` is our window; the flag asks for this session only.
    live.session = unsafe { WTSRegisterSessionNotification(hwnd, FOR_THIS_SESSION) } != 0;
    // SAFETY: `hwnd` is our window and the flag says the recipient is a window handle.
    let suspend = unsafe { RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE) };
    live.suspend = (suspend != 0).then_some(Notify(suspend as usize));
    let display_guid = windows_sys::core::GUID::from_u128(parse::GUID_DISPLAY_STATE);
    // SAFETY: the GUID lives for the call; `hwnd` is our window; the flag says window handle.
    let display = unsafe {
        RegisterPowerSettingNotification(hwnd, &raw const display_guid, DEVICE_NOTIFY_WINDOW_HANDLE)
    };
    live.display = (display != 0).then_some(Notify(display as usize));
    let done = Registrations {
        interface: live.interface.is_some(),
        session: live.session,
        suspend: live.suspend.is_some(),
        display: live.display.is_some(),
    };
    (live, done)
}

pub(crate) fn unregister_all(hwnd: HWND, live: &mut Live) {
    if let Some(Notify(raw)) = live.interface.take() {
        // SAFETY: `raw` came from `RegisterDeviceNotificationW` and is released once.
        unsafe { UnregisterDeviceNotification(raw as *mut c_void) };
    }
    if live.session {
        live.session = false;
        // SAFETY: `hwnd` was registered with `WTSRegisterSessionNotification`.
        unsafe { WTSUnRegisterSessionNotification(hwnd) };
    }
    if let Some(Notify(raw)) = live.suspend.take() {
        // SAFETY: `raw` came from `RegisterSuspendResumeNotification` and is released once.
        unsafe { UnregisterSuspendResumeNotification(raw as isize) };
    }
    if let Some(Notify(raw)) = live.display.take() {
        // SAFETY: `raw` came from `RegisterPowerSettingNotification` and is released once.
        unsafe { UnregisterPowerSettingNotification(raw as isize) };
    }
}

/// Open the volume with no access and register for its handle events.
pub(crate) fn register_handle(hwnd: HWND, guid_path: &str) -> Option<HandleReg> {
    let file = win_volume::open_volume(guid_path).ok()?;
    // SAFETY: the filter is fully initialised and lives for the call; the file handle stays
    // open as long as the registration (both live in `HandleReg`).
    let notify = unsafe {
        let filter = DEV_BROADCAST_HANDLE {
            dbch_size: size_of::<DEV_BROADCAST_HANDLE>() as u32,
            dbch_devicetype: DBT_DEVTYP_HANDLE,
            dbch_reserved: 0,
            dbch_handle: file.as_raw_handle(),
            dbch_hdevnotify: null_mut(),
            dbch_eventguid: windows_sys::core::GUID::from_u128(0),
            dbch_nameoffset: 0,
            dbch_data: [0],
        };
        RegisterDeviceNotificationW(
            hwnd,
            (&raw const filter).cast::<c_void>(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };
    (!notify.is_null()).then_some(HandleReg {
        file,
        notify: Notify(notify as usize),
    })
}

/// Release a handle registration and close its handle (in that order).
pub(crate) fn unregister_handle(reg: HandleReg) {
    // SAFETY: `reg.notify` came from `RegisterDeviceNotificationW` and is released once,
    // before the handle it watches is closed.
    unsafe { UnregisterDeviceNotification(reg.notify.0 as *mut c_void) };
    drop(reg.file);
}
