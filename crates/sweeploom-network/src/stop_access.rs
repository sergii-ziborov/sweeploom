//! Whether SweepLoom could end a process with the rights it already has. The
//! operating system decides: a process of another user, an elevated one and a
//! protected one all refuse. Nothing is sent to the process.

/// The operating system's answer for one process id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopAccess {
    /// The process can be ended without elevation.
    Allowed,
    /// Another user, elevated or protected: ending it needs more rights.
    Denied,
    /// The process is gone or the check is not possible here.
    Unknown,
}

/// Ask the operating system, without signalling the process.
#[must_use]
pub fn stop_access(pid: u32) -> StopAccess {
    imp(pid)
}

#[cfg(windows)]
fn imp(pid: u32) -> StopAccess {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE};

    if pid == 0 {
        return StopAccess::Denied;
    }
    // SAFETY: plain query; the handle, when valid, is closed right below.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if handle.is_null() {
        // SAFETY: reads the calling thread's last error.
        let code = unsafe { GetLastError() };
        return if code == ERROR_ACCESS_DENIED {
            StopAccess::Denied
        } else {
            StopAccess::Unknown
        };
    }
    // SAFETY: `handle` came from OpenProcess and is not used again.
    unsafe { CloseHandle(handle) };
    StopAccess::Allowed
}

#[cfg(unix)]
fn imp(pid: u32) -> StopAccess {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return StopAccess::Unknown;
    };
    if pid <= 0 {
        return StopAccess::Denied;
    }
    // SAFETY: signal 0 only checks that a signal could be sent.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return StopAccess::Allowed;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::EPERM) => StopAccess::Denied,
        _ => StopAccess::Unknown,
    }
}

#[cfg(not(any(windows, unix)))]
fn imp(_pid: u32) -> StopAccess {
    StopAccess::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_process_can_be_ended_by_us() {
        assert_eq!(stop_access(std::process::id()), StopAccess::Allowed);
    }

    #[test]
    fn the_idle_process_and_a_missing_pid_are_not_stoppable() {
        assert_eq!(stop_access(0), StopAccess::Denied);
        assert_ne!(stop_access(u32::MAX - 1), StopAccess::Allowed);
    }
}
