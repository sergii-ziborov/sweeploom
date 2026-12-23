//! Owned Windows handles and `DeviceIoControl` with a growing buffer. Owner: D1.
//!
//! Every handle is opened with access 0 unless a caller says otherwise, so no admin rights
//! are needed and nothing can be written. The byte readers and the buffer-growing loop are
//! plain functions that compile and are tested on every OS; only `Handle` talks to Windows.

use crate::DiskError;

/// Largest output buffer [`ioctl`] grows to.
pub const MAX_OUT: usize = 4 << 20;

/// `ERROR_INSUFFICIENT_BUFFER`.
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// `ERROR_MORE_DATA`.
pub const ERROR_MORE_DATA: u32 = 234;
/// `ERROR_HANDLE_EOF`.
pub const ERROR_HANDLE_EOF: u32 = 38;

/// The `CTL_CODE` macro of `winioctl.h`.
#[must_use]
pub const fn ctl_code(device: u32, function: u32, method: u32, access: u32) -> u32 {
    (device << 16) | (access << 14) | (function << 2) | method
}

/// IOCTL and FSCTL codes the readers use. All are `FILE_ANY_ACCESS`.
pub mod code {
    use super::ctl_code;

    /// `IOCTL_STORAGE_GET_DEVICE_NUMBER`.
    pub const STORAGE_GET_DEVICE_NUMBER: u32 = ctl_code(0x2d, 0x0420, 0, 0);
    /// `IOCTL_STORAGE_QUERY_PROPERTY`.
    pub const STORAGE_QUERY_PROPERTY: u32 = ctl_code(0x2d, 0x0500, 0, 0);
    /// `IOCTL_DISK_GET_DRIVE_GEOMETRY_EX`.
    pub const DISK_GET_DRIVE_GEOMETRY_EX: u32 = ctl_code(7, 0x28, 0, 0);
    /// `IOCTL_DISK_GET_DRIVE_LAYOUT_EX`.
    pub const DISK_GET_DRIVE_LAYOUT_EX: u32 = ctl_code(7, 0x14, 0, 0);
    /// `IOCTL_DISK_GET_DISK_ATTRIBUTES`.
    pub const DISK_GET_DISK_ATTRIBUTES: u32 = ctl_code(7, 0x3c, 0, 0);
    /// `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`.
    pub const VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = ctl_code(0x56, 0, 0, 0);
    /// `FSCTL_GET_RETRIEVAL_POINTERS` (`METHOD_NEITHER`).
    pub const GET_RETRIEVAL_POINTERS: u32 = ctl_code(9, 28, 3, 0);
    /// `FSCTL_GET_VOLUME_BITMAP` (`METHOD_NEITHER`).
    pub const GET_VOLUME_BITMAP: u32 = ctl_code(9, 27, 3, 0);
    /// `FSCTL_GET_NTFS_VOLUME_DATA`.
    pub const GET_NTFS_VOLUME_DATA: u32 = ctl_code(9, 25, 0, 0);
    /// `FSCTL_IS_VOLUME_DIRTY`.
    pub const IS_VOLUME_DIRTY: u32 = ctl_code(9, 30, 0, 0);
}

/// Words for a Windows error code, as a [`DiskError`].
#[must_use]
pub fn map_error(code: u32) -> DiskError {
    match code {
        5 => DiskError::Denied { admin_helps: true },
        2 | 3 | 1167 => DiskError::NotFound,
        1 | 50 | 120 => DiskError::Unsupported("the device does not support this request"),
        21 => DiskError::Io("The device is not ready.".to_owned()),
        32 => DiskError::Io("The file is in use by another program.".to_owned()),
        other => DiskError::Io(format!("Windows error {other}")),
    }
}

/// Call `call` with a zeroed buffer of `initial` bytes, doubling it on
/// `ERROR_INSUFFICIENT_BUFFER` and `ERROR_MORE_DATA` up to [`MAX_OUT`]. `call` returns the
/// bytes written or the Windows error code.
pub fn grow<F>(initial: usize, mut call: F) -> Result<Vec<u8>, DiskError>
where
    F: FnMut(&mut [u8]) -> Result<usize, u32>,
{
    let mut size = initial.clamp(64, MAX_OUT);
    loop {
        let mut buf = vec![0_u8; size];
        match call(&mut buf) {
            Ok(written) => {
                buf.truncate(written.min(size));
                return Ok(buf);
            }
            Err(ERROR_INSUFFICIENT_BUFFER | ERROR_MORE_DATA) if size < MAX_OUT => {
                size = (size * 2).min(MAX_OUT);
            }
            Err(code) => return Err(map_error(code)),
        }
    }
}

/// UTF-16 with a terminating NUL, for Win32 calls.
#[must_use]
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Text up to the first NUL.
#[must_use]
pub fn from_wide(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// The strings of a double-NUL terminated list.
#[must_use]
pub fn from_multi_wide(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn short() -> DiskError {
    DiskError::Parse("A reply from Windows is shorter than expected.".to_owned())
}

/// Byte at `at`.
pub fn u8_at(bytes: &[u8], at: usize) -> Result<u8, DiskError> {
    bytes.get(at).copied().ok_or_else(short)
}

/// Little-endian `u16` at `at`.
pub fn u16_at(bytes: &[u8], at: usize) -> Result<u16, DiskError> {
    let part = bytes.get(at..at + 2).ok_or_else(short)?;
    Ok(u16::from_le_bytes([part[0], part[1]]))
}

/// Little-endian `u32` at `at`.
pub fn u32_at(bytes: &[u8], at: usize) -> Result<u32, DiskError> {
    let part = bytes.get(at..at + 4).ok_or_else(short)?;
    Ok(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}

/// Little-endian `u64` at `at`.
pub fn u64_at(bytes: &[u8], at: usize) -> Result<u64, DiskError> {
    let part = bytes.get(at..at + 8).ok_or_else(short)?;
    let mut raw = [0_u8; 8];
    raw.copy_from_slice(part);
    Ok(u64::from_le_bytes(raw))
}

/// Little-endian `i64` at `at`.
pub fn i64_at(bytes: &[u8], at: usize) -> Result<i64, DiskError> {
    u64_at(bytes, at).map(|value| value as i64)
}

/// Little-endian `u128` at `at`.
pub fn u128_at(bytes: &[u8], at: usize) -> Result<u128, DiskError> {
    let part = bytes.get(at..at + 16).ok_or_else(short)?;
    let mut raw = [0_u8; 16];
    raw.copy_from_slice(part);
    Ok(u128::from_le_bytes(raw))
}

/// Sixteen bytes at `at`.
pub fn guid_at(bytes: &[u8], at: usize) -> Result<[u8; 16], DiskError> {
    let part = bytes.get(at..at + 16).ok_or_else(short)?;
    let mut raw = [0_u8; 16];
    raw.copy_from_slice(part);
    Ok(raw)
}

/// A Windows handle that closes on drop.
pub struct Handle {
    #[cfg(windows)]
    raw: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Handle {
    /// Open `path` with `access`, `share` and `flags`. Never creates anything.
    pub fn open_with(path: &str, access: u32, share: u32, flags: u32) -> Result<Self, DiskError> {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING};
        let name = wide(path);
        // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call; the
        // security attributes and template handle are null, which the API allows.
        let raw = unsafe {
            CreateFileW(
                name.as_ptr(),
                access,
                share,
                std::ptr::null(),
                OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return Err(map_error(last_error()));
        }
        Ok(Self { raw })
    }

    /// Open `path` with access 0 and read/write sharing: queries only.
    pub fn open_query(path: &str) -> Result<Self, DiskError> {
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        Self::open_with(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, 0)
    }

    /// One in-place `DeviceIoControl`, for protocols such as SCSI pass-through whose
    /// data buffer is referenced by a pointer inside the input itself.
    pub fn control_in_place(&self, code: u32, buffer: &mut [u8]) -> Result<usize, u32> {
        use windows_sys::Win32::System::IO::DeviceIoControl;
        let mut written = 0_u32;
        let pointer = buffer.as_mut_ptr();
        // SAFETY: the handle is live; one allocation backs both the input and output for the
        // duration of this synchronous call, as SCSI_PASS_THROUGH_DIRECT requires. No Rust
        // references alias it across the FFI call, and no overlapped I/O is used.
        let ok = unsafe {
            DeviceIoControl(
                self.raw,
                code,
                pointer.cast(),
                buffer.len() as u32,
                pointer.cast(),
                buffer.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(last_error())
        } else {
            Ok(written as usize)
        }
    }

    /// One `DeviceIoControl` into `out`: bytes written, or the Windows error code.
    pub fn control(&self, code: u32, input: &[u8], out: &mut [u8]) -> Result<usize, u32> {
        let (ok, written, error) = self.call(code, input, out);
        if ok { Ok(written) } else { Err(error) }
    }

    /// Like [`Self::control`], but `ERROR_MORE_DATA` is a success that carries data: the bytes
    /// written and whether more remain. The retrieval-pointer and bitmap controls answer so.
    pub fn control_partial(
        &self,
        code: u32,
        input: &[u8],
        out: &mut [u8],
    ) -> Result<(usize, bool), u32> {
        match self.call(code, input, out) {
            (true, written, _) => Ok((written, false)),
            (false, written, ERROR_MORE_DATA) => Ok((written, true)),
            (false, _, error) => Err(error),
        }
    }

    /// `(ok, bytes written, error code)` of one `DeviceIoControl`.
    fn call(&self, code: u32, input: &[u8], out: &mut [u8]) -> (bool, usize, u32) {
        use windows_sys::Win32::System::IO::DeviceIoControl;
        let mut written = 0_u32;
        let input_ptr = if input.is_empty() {
            std::ptr::null()
        } else {
            input.as_ptr().cast()
        };
        // SAFETY: the handle is live; the input and output pointers and lengths describe
        // slices that outlive the call; `written` is a live out slot; no overlapped I/O.
        let ok = unsafe {
            DeviceIoControl(
                self.raw,
                code,
                input_ptr,
                input.len() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        let error = if ok == 0 { last_error() } else { 0 };
        (ok != 0, written as usize, error)
    }
}

#[cfg(windows)]
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `raw` is a handle this value owns and closes exactly once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.raw) };
    }
}

/// `GetLastError`.
#[cfg(windows)]
#[must_use]
pub fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last-error slot.
    unsafe { windows_sys::Win32::Foundation::GetLastError() }
}

/// Run `code` on `handle` with `input`, growing the output from `initial_out` bytes.
pub fn ioctl(
    handle: &Handle,
    code: u32,
    input: &[u8],
    initial_out: usize,
) -> Result<Vec<u8>, DiskError> {
    #[cfg(windows)]
    {
        grow(initial_out, |out| handle.control(code, input, out))
    }
    #[cfg(not(windows))]
    {
        let _ = (handle, code, input, initial_out);
        Err(DiskError::Unsupported("Windows only"))
    }
}
