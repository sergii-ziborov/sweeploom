#![allow(unsafe_code)]
//! Narrow Restart Manager FFI surface. No process is signalled here.
use std::collections::HashSet;
use std::path::PathBuf;

use sweeploom_core::ProcessKey;
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmCritical, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};

use super::ProcessLock;

struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}

pub(super) fn locking_processes(paths: &[PathBuf]) -> Result<Vec<ProcessLock>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let session = start()?;
    let wide: Vec<Vec<u16>> = paths
        .iter()
        .map(|path| {
            normalize_rm_path(&path.to_string_lossy())
                .encode_utf16()
                .chain(Some(0))
                .collect()
        })
        .collect();
    let pointers: Vec<*const u16> = wide.iter().map(|path| path.as_ptr()).collect();
    let count = u32::try_from(pointers.len()).map_err(|_| "Too many locked paths".to_owned())?;
    let status = unsafe {
        RmRegisterResources(
            session.0,
            count,
            pointers.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    };
    check(status, "RmRegisterResources")?;
    read_lockers(session.0)
}

fn start() -> Result<Session, String> {
    let mut handle = 0;
    let mut key = [0_u16; CCH_RM_SESSION_KEY as usize + 1];
    let status = unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) };
    check(status, "RmStartSession")?;
    Ok(Session(handle))
}

fn read_lockers(session: u32) -> Result<Vec<ProcessLock>, String> {
    let mut needed = 0;
    let mut count = 0;
    let mut reasons = 0;
    let first = unsafe {
        RmGetList(
            session,
            &mut needed,
            &mut count,
            std::ptr::null_mut(),
            &mut reasons,
        )
    };
    if first != ERROR_SUCCESS && first != ERROR_MORE_DATA {
        return Err(format!("RmGetList failed with Windows error {first}"));
    }
    if needed == 0 {
        return Ok(Vec::new());
    }
    let mut raw = vec![RM_PROCESS_INFO::default(); needed as usize];
    count = needed;
    let status = unsafe {
        RmGetList(
            session,
            &mut needed,
            &mut count,
            raw.as_mut_ptr(),
            &mut reasons,
        )
    };
    check(status, "RmGetList")?;
    let current = std::process::id();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for info in raw.into_iter().take(count as usize) {
        let start = parts_to_unix_ms(
            info.Process.ProcessStartTime.dwLowDateTime,
            info.Process.ProcessStartTime.dwHighDateTime,
        )
        .unwrap_or(0);
        let Some(key) = acceptable(
            info.Process.dwProcessId,
            start,
            info.ApplicationType,
            current,
        ) else {
            continue;
        };
        if seen.insert(key) {
            out.push(ProcessLock {
                key,
                name: wide_text(&info.strAppName),
            });
        }
    }
    Ok(out)
}

fn check(status: u32, name: &str) -> Result<(), String> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("{name} failed with Windows error {status}"))
    }
}

fn wide_text(text: &[u16]) -> String {
    let end = text.iter().position(|ch| *ch == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

pub(crate) fn acceptable(pid: u32, start: u64, app_type: i32, current: u32) -> Option<ProcessKey> {
    if pid == current || start == 0 || app_type == RmCritical {
        return None;
    }
    Some(ProcessKey {
        pid,
        started_at_unix_ms: start,
    })
}

pub(crate) fn parts_to_unix_ms(low: u32, high: u32) -> Option<u64> {
    let ticks = (u64::from(high) << 32) | u64::from(low);
    let milliseconds = ticks / 10_000;
    milliseconds.checked_sub(11_644_473_600_000)
}

pub(crate) fn normalize_rm_path(path: &str) -> String {
    if let Some(path) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{path}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}
