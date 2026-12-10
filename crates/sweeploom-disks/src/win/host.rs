//! Host facts: boot volume, app volume, profile, page files, battery, elevation. Owner: D1.
//! Frozen signature `is_elevated` (Disks P0).
//!
//! **Stub.**

use crate::DiskError;
use crate::model_volume::HostFacts;

/// This process runs elevated (`TokenElevation`).
#[must_use]
pub fn is_elevated() -> bool {
    false
}

/// Facts the safety rules need.
pub fn facts() -> Result<HostFacts, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
