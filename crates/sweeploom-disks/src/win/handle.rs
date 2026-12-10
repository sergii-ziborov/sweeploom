//! Owned Windows handles and `DeviceIoControl` with a growing buffer. Owner: D1.
//!
//! **Stub.** D1 opens handles with access 0 and grows the buffer on error 122 and 234, up to 4 MiB.

use crate::DiskError;

/// A Windows handle that closes on drop.
pub struct Handle;

/// Run `code` on `handle` with `input`, growing the output from `initial_out` bytes.
pub fn ioctl(
    _handle: &Handle,
    _code: u32,
    _input: &[u8],
    _initial_out: usize,
) -> Result<Vec<u8>, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
