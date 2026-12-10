//! Partition layout parsing and free-gap computation. Owner: D1.
//!
//! **Stub.** `free_extents` is pure; D1 implements it with the GPT usable-area rules of section 5.1.

use crate::model::{Extent, Partition, TableStyle};

/// Unallocated gaps of at least 16 MiB on a disk of `size` bytes.
#[must_use]
pub fn free_extents(_size: u64, _style: TableStyle, _partitions: &[Partition]) -> Vec<Extent> {
    Vec::new()
}
