//! Windows service list: `EnumServicesStatusExW` over the local service
//! control manager, read-only, no administrator rights.

use std::collections::HashMap;
use std::ptr;
use std::slice;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, GetLastError};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_WIN32,
};

/// Most calls one listing makes: the list is a few hundred entries.
const MAX_ROUNDS: usize = 16;

/// A NUL-terminated UTF-16 string, or empty for a null pointer.
///
/// # Safety
/// `text` is null or points at a NUL-terminated UTF-16 string that stays
/// valid for the call.
unsafe fn wide(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: the caller guarantees the string ends with a NUL.
    while unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` units before the NUL were just read.
    String::from_utf16_lossy(unsafe { slice::from_raw_parts(text, len) })
}

/// Running services by the pid of the process that hosts them.
pub(crate) fn load() -> HashMap<u32, Vec<String>> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    // SAFETY: null machine and database names mean the local, active database.
    let manager = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if manager.is_null() {
        return out;
    }
    // `u64` units keep the buffer aligned for ENUM_SERVICE_STATUS_PROCESSW.
    let mut buffer = vec![0_u64; 8192];
    let mut resume = 0_u32;
    for _ in 0..MAX_ROUNDS {
        let (mut needed, mut count) = (0_u32, 0_u32);
        // SAFETY: `buffer` is writable for `buffer.len() * 8` bytes; the other
        // arguments are live locals; no group filter.
        let ok = unsafe {
            EnumServicesStatusExW(
                manager,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                ptr::null(),
            )
        };
        // SAFETY: reads the calling thread's last error, nothing else.
        let more = ok == 0 && unsafe { GetLastError() } == ERROR_MORE_DATA;
        if ok == 0 && !more {
            break;
        }
        let items = buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>();
        for index in 0..count as usize {
            // SAFETY: the call wrote `count` entries at the start of `buffer`,
            // and their name pointers point inside it.
            let (pid, name) = unsafe {
                let item = &*items.add(index);
                (
                    item.ServiceStatusProcess.dwProcessId,
                    wide(item.lpServiceName),
                )
            };
            if pid != 0 && !name.is_empty() {
                out.entry(pid).or_default().push(name);
            }
        }
        if !more {
            break;
        }
        let want = (needed as usize).div_ceil(8) + 64;
        if want > buffer.len() {
            buffer.resize(want, 0);
        }
    }
    // SAFETY: `manager` was opened above and is closed once.
    unsafe { CloseServiceHandle(manager) };
    out
}
