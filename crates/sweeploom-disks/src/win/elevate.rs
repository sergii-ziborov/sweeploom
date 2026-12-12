//! Launching the helper through `ShellExecuteExW("runas")`. Owner: D2.
//!
//! Blocks while the permission prompt shows, so it runs on the runner thread only.
//! Cancelling the prompt (error 1223) is `Declined`, not a failure.

use crate::DiskError;

/// Windows' "the operation was cancelled by the user".
pub const ERROR_CANCELLED: u32 = 1223;

/// The parameters of the helper's command line.
#[must_use]
pub fn parameters(argument: &str) -> String {
    format!("{} {argument}", crate::helper::FLAG)
}

/// What a failed launch means.
#[must_use]
pub fn launch_error(code: u32) -> Launch {
    if code == ERROR_CANCELLED {
        Launch::Declined
    } else {
        Launch::Failed(DiskError::Io(format!(
            "Windows could not start the helper ({code})."
        )))
    }
}

/// Why no helper runs.
#[derive(Debug)]
pub enum Launch {
    /// The permission prompt was cancelled.
    Declined,
    /// Windows refused.
    Failed(DiskError),
}

#[cfg(windows)]
pub use sys::{Helper, launch};

#[cfg(windows)]
mod sys {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessId, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};

    use super::{Launch, launch_error, parameters};
    use crate::DiskError;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The running helper process.
    pub struct Helper {
        handle: HANDLE,
        /// Its process id.
        pub pid: u32,
    }

    // SAFETY: a process handle may be used from any thread.
    unsafe impl Send for Helper {}
    // SAFETY: as above; every use is a read-only query.
    unsafe impl Sync for Helper {}

    impl Helper {
        /// The exit code, or `None` while it runs.
        #[must_use]
        pub fn exit_code(&self) -> Option<i32> {
            let mut code = 0u32;
            // SAFETY: valid handle and out pointer.
            let ok = unsafe { GetExitCodeProcess(self.handle, &mut code) } != 0;
            (ok && code != STILL_ACTIVE as u32).then_some(code as i32)
        }

        /// Wait up to `millis` for it to end; then its exit code.
        #[must_use]
        pub fn wait(&self, millis: u32) -> Option<i32> {
            // SAFETY: valid handle.
            unsafe { WaitForSingleObject(self.handle, millis) };
            self.exit_code()
        }
    }

    impl Drop for Helper {
        fn drop(&mut self) {
            // SAFETY: the handle came from ShellExecuteExW and is closed once.
            unsafe { CloseHandle(self.handle) };
        }
    }

    /// Start this executable elevated with `--disk-op <argument>`, hidden, owned by the
    /// foreground window. Blocks while the permission prompt shows.
    pub fn launch(argument: &str) -> Result<Helper, Launch> {
        let exe =
            std::env::current_exe().map_err(|e| Launch::Failed(DiskError::Io(e.to_string())))?;
        let file = wide(&exe.to_string_lossy());
        let verb = wide("runas");
        let params = wide(&parameters(argument));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            // SAFETY: no arguments; returns a window handle or null.
            hwnd: unsafe { GetForegroundWindow() },
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: params.as_ptr(),
            nShow: SW_HIDE,
            ..SHELLEXECUTEINFOW::default()
        };
        // SAFETY: every string is NUL-terminated and outlives the call.
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            // SAFETY: reads this thread's last error.
            return Err(launch_error(unsafe { GetLastError() }));
        }
        if info.hProcess.is_null() {
            return Err(launch_error(0));
        }
        // SAFETY: the process handle is valid.
        let pid = unsafe { GetProcessId(info.hProcess) };
        Ok(Helper {
            handle: info.hProcess,
            pid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_the_prompt_is_declined() {
        assert!(matches!(launch_error(1223), Launch::Declined));
        assert!(matches!(launch_error(5), Launch::Failed(DiskError::Io(_))));
        assert_eq!(parameters("abc"), "--disk-op abc");
    }
}
