//! GNU link smoke: the Windows calls this crate will make, run once with `--ignored`. No network
//! change: it opens and closes a WLAN handle, reads a drive type and closes an invalid event handle.

#[cfg(windows)]
#[test]
#[ignore = "links the real Windows APIs; run once with --ignored on the GNU toolchain"]
fn the_windows_apis_link_and_answer() {
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows_sys::Win32::NetworkManagement::WiFi::{WlanCloseHandle, WlanOpenHandle};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::System::EventLog::EvtClose;

    let mut version = 0_u32;
    let mut handle: HANDLE = std::ptr::null_mut();
    // SAFETY: both out-pointers refer to live locals; a null reserved pointer is required by the API.
    let opened = unsafe { WlanOpenHandle(2, std::ptr::null(), &mut version, &mut handle) };
    // 1062 (ERROR_SERVICE_NOT_ACTIVE) is a valid answer on a machine with no WLAN service.
    assert!(
        opened == ERROR_SUCCESS || opened == 1062,
        "WlanOpenHandle gave {opened}"
    );
    if opened == ERROR_SUCCESS {
        // SAFETY: `handle` came from a successful WlanOpenHandle and is closed once.
        let closed = unsafe { WlanCloseHandle(handle, std::ptr::null()) };
        assert_eq!(closed, ERROR_SUCCESS);
    }
    let root: Vec<u16> = "C:\\".encode_utf16().chain(Some(0)).collect();
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    assert_eq!(kind, 3, "C: is a fixed drive here");
    // SAFETY: closing the null handle is a defined no-op that reports an error and changes nothing.
    let ok = unsafe { EvtClose(0) };
    assert_eq!(ok, 0);
}
