//! The Windows side of the pipe: overlapped handles, the DACL, PIDs, images and the SID.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GENERIC_READ,
    GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
};

use super::{full_name, sddl};
use crate::DiskError;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last error.
    unsafe { GetLastError() }
}

fn io_error(what: &str) -> DiskError {
    DiskError::Io(format!("{what} failed ({})", last_error()))
}

/// A handle closed on drop.
struct Owned(HANDLE);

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

fn event() -> Result<Owned, DiskError> {
    // SAFETY: an unnamed manual-reset event with default security.
    let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(io_error("CreateEventW"));
    }
    Ok(Owned(handle))
}

/// One end of the pipe, overlapped.
pub struct Pipe(Owned);

impl Pipe {
    /// The helper's server end, admitting only SYSTEM, Administrators and `sid`.
    pub fn serve(name: &str, sid: &str) -> Result<Self, DiskError> {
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
            return Err(io_error("ConvertStringSecurityDescriptor"));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let path = wide(&full_name(name));
        // SAFETY: every pointer is valid for the call; the descriptor is freed after it.
        let handle = unsafe {
            let handle = CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
                0,
                &attributes,
            );
            LocalFree(descriptor);
            handle
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io_error("CreateNamedPipeW"));
        }
        Ok(Self(Owned(handle)))
    }

    /// Wait up to `timeout` for the client. False on timeout.
    pub fn wait_client(&self, timeout: Duration) -> Result<bool, DiskError> {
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
                ERROR_IO_PENDING => {}
                _ => return Err(io_error("ConnectNamedPipe")),
            }
            let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
            let mut bytes = 0u32;
            if WaitForSingleObject(done.0, millis) == WAIT_OBJECT_0 {
                return Ok(GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 0) != 0);
            }
            CancelIoEx(self.0.0, &overlapped);
            GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 1);
        }
        Ok(false)
    }

    /// The GUI's client end, retried every 100 ms until `deadline` while `alive` says the
    /// helper still runs.
    pub fn connect(
        name: &str,
        deadline: Instant,
        alive: &dyn Fn() -> bool,
    ) -> Result<Self, DiskError> {
        let path = wide(&full_name(name));
        loop {
            // SAFETY: `path` is NUL-terminated and outlives the call.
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
            if Instant::now() > deadline || !alive() {
                return Err(DiskError::Timeout);
            }
            std::thread::sleep(Duration::from_millis(100));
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

    fn io(&self, read: bool, buffer: *mut u8, len: u32) -> Result<usize, DiskError> {
        let done = event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: done.0,
            ..OVERLAPPED::default()
        };
        let mut bytes = 0u32;
        // SAFETY: `buffer` holds `len` bytes; the call waits for completion, so the buffer
        // and the OVERLAPPED outlive the operation.
        let ok = unsafe {
            let started = if read {
                ReadFile(self.0.0, buffer, len, std::ptr::null_mut(), &mut overlapped)
            } else {
                WriteFile(self.0.0, buffer, len, std::ptr::null_mut(), &mut overlapped)
            };
            (started != 0 || last_error() == ERROR_IO_PENDING)
                && GetOverlappedResult(self.0.0, &overlapped, &mut bytes, 1) != 0
        };
        match (ok, last_error()) {
            (true, _) => Ok(bytes as usize),
            (false, ERROR_BROKEN_PIPE) => Ok(0),
            (false, _) => Err(io_error(if read { "ReadFile" } else { "WriteFile" })),
        }
    }

    /// Read some bytes; 0 means the other end closed.
    pub fn read(&self, buffer: &mut [u8]) -> Result<usize, DiskError> {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        self.io(true, buffer.as_mut_ptr(), len)
    }

    /// Write one line (a newline is added).
    pub fn write_line(&self, line: &str) -> Result<(), DiskError> {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\n');
        let mut at = 0;
        while at < bytes.len() {
            let len = u32::try_from(bytes.len() - at).unwrap_or(u32::MAX);
            let wrote = self.io(false, bytes[at..].as_mut_ptr(), len)?;
            if wrote == 0 {
                return Err(DiskError::Io("the pipe closed".into()));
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

/// The executable of process `pid`.
#[must_use]
pub fn image_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed by `Owned`; the buffer is sized for the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = Owned(process);
        let mut buffer = vec![0u16; 32 * 1024];
        let mut len = buffer.len() as u32;
        if QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(
            &buffer[..len as usize],
        )))
    }
}

/// The SID of this process's user, as `S-1-5-…`.
pub fn current_sid() -> Result<String, DiskError> {
    // SAFETY: the token handle is closed by `Owned`; the buffer is 8-byte aligned and
    // sized as GetTokenInformation asks; the string is freed with LocalFree.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io_error("OpenProcessToken"));
        }
        let token = Owned(token);
        let mut buffer = vec![0u64; 128];
        let mut len = 0u32;
        let size = (buffer.len() * 8) as u32;
        let info = buffer.as_mut_ptr().cast();
        if GetTokenInformation(token.0, TokenUser, info, size, &mut len) == 0 {
            return Err(io_error("GetTokenInformation"));
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(io_error("ConvertSidToStringSidW"));
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(sid)
    }
}
