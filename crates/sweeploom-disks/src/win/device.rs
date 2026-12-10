//! Per-disk device properties: model, bus, SSD or HDD, TRIM, size. Owner: D1.
//!
//! **Stub.**

use crate::DiskError;
use crate::model::Disk;

/// Read `\\.\PhysicalDrive{number}` with access 0 and fill a `Disk` (partitions left empty).
pub fn read_disk(_number: u32) -> Result<Disk, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
