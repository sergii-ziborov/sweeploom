//! The Windows snapshot. Owner: D1. Frozen signature (Disks P0).
//!
//! **Stub.**

use crate::DiskError;
use crate::model::DiskSnapshot;

/// Read every disk, partition and volume without admin rights, in under 100 ms.
pub fn snapshot() -> Result<DiskSnapshot, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
