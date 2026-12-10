//! Volume enumeration: letters, labels, file systems, space. Owner: D1.
//!
//! **Stub.**

use crate::DiskError;
use crate::model_volume::Volume;

/// Every volume the OS knows, with letters, label, file system and space.
pub fn list() -> Result<Vec<Volume>, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
