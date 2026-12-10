//! The named pipe between the GUI and the helper. Owner: D2.
//!
//! **Stub.**

use crate::DiskError;

/// Connect to `\\.\pipe\{name}` as the client and verify the server process.
pub fn connect(_name: &str) -> Result<(), DiskError> {
    Err(DiskError::Unsupported("stub"))
}
