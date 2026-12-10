//! Launching the helper through `ShellExecuteExW("runas")`. Owner: D2.
//!
//! **Stub.** Nothing is launched.

use crate::DiskError;

/// Start this executable elevated with `--disk-op <argument>`. Blocks while the permission prompt shows.
pub fn launch(_argument: &str) -> Result<u32, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
