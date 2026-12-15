//! The Windows side of the pipe: overlapped handles, the DACL and the end-point PIDs.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING,
    ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};

use super::{PipeError, full_name, sddl};

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last error.
    unsafe { GetLastError() }
}

pub(super) fn os_error(what: &str) -> PipeError {
    PipeError::Os(format!("{what} failed ({})", last_error()))
}

/// A handle closed on drop.
pub(super) struct Owned(pub(super) HANDLE);

// SAFETY: a kernel handle can be used from any thread; overlapped I/O on it is
// thread-safe as long as each operation has its own OVERLAPPED, which `io` ensures.
unsafe impl Send for Owned {}
// SAFETY: as above.
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle is owned and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn event() -> Result<Owned, PipeError> {
    // SAFETY: an unnamed manual-reset event with default security.
    let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(os_error("CreateEventW"));
    }
    Ok(Owned(handle))
}

fn millis(timeout: Option<Duration>) -> u32 {
    timeout.map_or(INFINITE, |left| {
        u32::try_from(left.as_millis()).map_or(INFINITE - 1, |ms| ms.min(INFINITE - 1))
    })
}

/// One end of the pipe, overlapped.
pub struct Pipe(Owned);

impl Pipe {
    /// A server instance that admits only SYSTEM and `sid`. `first` adds
    /// `FILE_FLAG_FIRST_PIPE_INSTANCE`: use it whenever this process holds no instance yet.
    pub fn serve(name: &str, sid: &str, first: bool) -> Result<Self, PipeError> {
        let text = wide(&sddl(sid));
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `text` is NUL-terminated; the descriptor is freed with LocalFree below.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(os_error("ConvertStringSecurityDescriptor"));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let path = wide(&full_name(name));
        let flag = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
        // SAFETY: every pointer is valid for the call; the descriptor is freed after it.
        let (handle, error) = unsafe {
            let handle = CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_DUPLEX | flag | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                &attributes,
            );
            let error = last_error();
            LocalFree(descriptor);
            (handle, error)
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(if first && error == ERROR_ACCESS_DENIED {
                PipeError::Taken
            } else {
                PipeError::Os(format!("CreateNamedPipeW failed ({error})"))
            });
        }
        Ok(Self(Owned(handle)))
    }

    /// Wait up to `timeout` for a client. False on timeout or when the client already left.
    pub fn wait_client(&self, timeout: Duration) -> Result<bool, PipeError> {
        let done = event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: done.0,
            ..OVERLAPPED::default()
        };
        // SAFETY: the OVERLAPPED and its event outlive the operation: it completes or is
        // cancelled and awaited before this function returns.
        unsafe {
            if ConnectNamedPipe(self.0.0, &mut overlapped) != 0 {
                return Ok(true);
            }
            match last_error() {
                ERROR_PIPE_CONNECTED => return Ok(true),
                ERROR_NO_DATA => {
                    DisconnectNamedPipe(self.0.0);
                    return Ok(false);
                }
                ERROR_IO_PENDING => {}
                _ => return Err(os_error("ConnectNamedPipe")),
            }
            let mut bytes = 0u32;
            if WaitForSingleObject(done.0, millis(Some(timeout))) == WAIT_OBJECT_0 {
                return Ok(GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 0) != 0);
            }
            CancelIoEx(self.0.0, &overlapped);
            GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 1);
        }
        Ok(false)
    }

    /// The client end. A busy pipe is retried until `deadline`; a missing one fails at once.
    pub fn connect(name: &str, deadline: Instant) -> Result<Self, PipeError> {
        let path = wide(&full_name(name));
        loop {
            // SAFETY: `path` is NUL-terminated and outlives the call. Identification level only:
            // the server cannot act as this process.
            let handle = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                return Ok(Self(Owned(handle)));
            }
            match last_error() {
                ERROR_FILE_NOT_FOUND => return Err(PipeError::NotFound),
                ERROR_PIPE_BUSY if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                ERROR_PIPE_BUSY => return Err(PipeError::Timeout),
                _ => return Err(os_error("CreateFileW")),
            }
        }
    }

    /// The process on the other end, as seen by the server.
    #[must_use]
    pub fn client_pid(&self) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: valid handle and out pointer.
        (unsafe { GetNamedPipeClientProcessId(self.0.0, &mut pid) } != 0).then_some(pid)
    }

    /// The process serving the pipe, as seen by the client.
    #[must_use]
    pub fn server_pid(&self) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: valid handle and out pointer.
        (unsafe { GetNamedPipeServerProcessId(self.0.0, &mut pid) } != 0).then_some(pid)
    }

    fn io(
        &self,
        read: bool,
        buffer: *mut u8,
        len: u32,
        timeout: Option<Duration>,
    ) -> Result<usize, PipeError> {
        let done = event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: done.0,
            ..OVERLAPPED::default()
        };
        let mut bytes = 0u32;
        // SAFETY: `buffer` holds `len` bytes; the operation completes, or is cancelled and
        // awaited, before this returns, so the buffer and the OVERLAPPED outlive it.
        unsafe {
            let started = if read {
                ReadFile(self.0.0, buffer, len, std::ptr::null_mut(), &mut overlapped)
            } else {
                WriteFile(self.0.0, buffer, len, std::ptr::null_mut(), &mut overlapped)
            };
            if started == 0 {
                match last_error() {
                    ERROR_IO_PENDING => {}
                    ERROR_BROKEN_PIPE | ERROR_NO_DATA => return Err(PipeError::Closed),
                    _ => return Err(os_error(if read { "ReadFile" } else { "WriteFile" })),
                }
            }
            if WaitForSingleObject(done.0, millis(timeout)) != WAIT_OBJECT_0 {
                CancelIoEx(self.0.0, &overlapped);
                if GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 1) != 0 && bytes > 0 {
                    return Ok(bytes as usize);
                }
                return Err(PipeError::Timeout);
            }
            if GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 0) == 0 {
                return match last_error() {
                    ERROR_BROKEN_PIPE | ERROR_NO_DATA => Err(PipeError::Closed),
                    _ => Err(os_error("GetOverlappedResult")),
                };
            }
        }
        Ok(bytes as usize)
    }

    /// Read some bytes, waiting at most `timeout` (`None`: no limit). 0 means the other end closed.
    pub fn read(&self, buffer: &mut [u8], timeout: Option<Duration>) -> Result<usize, PipeError> {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        match self.io(true, buffer.as_mut_ptr(), len, timeout) {
            Err(PipeError::Closed) => Ok(0),
            other => other,
        }
    }

    /// Write one line (a newline is added). The copy is wiped afterwards: a line can hold a
    /// passphrase.
    pub fn write_line(&self, line: &str) -> Result<(), PipeError> {
        let mut bytes = zeroize::Zeroizing::new(line.as_bytes().to_vec());
        bytes.push(b'\n');
        let mut at = 0;
        while at < bytes.len() {
            let len = u32::try_from(bytes.len() - at).unwrap_or(u32::MAX);
            let wrote = self.io(false, bytes[at..].as_mut_ptr(), len, None)?;
            if wrote == 0 {
                return Err(PipeError::Closed);
            }
            at += wrote;
        }
        Ok(())
    }

    /// Stop a read blocked in another thread.
    pub fn cancel(&self) {
        // SAFETY: cancels every pending operation on a valid handle.
        unsafe { CancelIoEx(self.0.0, std::ptr::null()) };
    }
}
