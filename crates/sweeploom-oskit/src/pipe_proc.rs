//! Who a process is: its executable and the SID of its user.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};

use super::PipeError;
use super::sys::{Owned, os_error};

fn open(pid: u32) -> Option<Owned> {
    // SAFETY: plain call; a null result is handled.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!process.is_null()).then_some(Owned(process))
}

/// The executable of process `pid`.
#[must_use]
pub fn image_of(pid: u32) -> Option<PathBuf> {
    let process = open(pid)?;
    let mut buffer = vec![0u16; 32 * 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: the handle is valid; the buffer holds `len` UTF-16 units.
    if unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &buffer[..len as usize],
    )))
}

/// The user SID of the process handle `process`, as `S-1-5-…`.
fn sid_of_process(process: HANDLE) -> Result<String, PipeError> {
    // SAFETY: the token handle is closed by `Owned`; the buffer is 8-byte aligned and
    // sized as GetTokenInformation asks; the string is freed with LocalFree.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(os_error("OpenProcessToken"));
        }
        let token = Owned(token);
        let mut buffer = vec![0u64; 128];
        let mut len = 0u32;
        let size = (buffer.len() * 8) as u32;
        let info = buffer.as_mut_ptr().cast();
        if GetTokenInformation(token.0, TokenUser, info, size, &mut len) == 0 {
            return Err(os_error("GetTokenInformation"));
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(os_error("ConvertSidToStringSidW"));
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(sid)
    }
}

/// The SID of this process's user.
pub fn current_sid() -> Result<String, PipeError> {
    // SAFETY: the pseudo handle of this process needs no close.
    sid_of_process(unsafe { GetCurrentProcess() })
}

/// The SID of the user that runs process `pid`. An error when the process cannot be opened.
pub fn sid_of(pid: u32) -> Result<String, PipeError> {
    let process = open(pid).ok_or_else(|| os_error("OpenProcess"))?;
    sid_of_process(process.0)
}
