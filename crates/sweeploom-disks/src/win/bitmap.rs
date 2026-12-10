//! Cluster bitmaps and file extents. Owner: D1. Frozen signatures `volume_bitmap` and
//! `is_dirty` (Disks P0).
//!
//! **Stub.**

use std::path::Path;

use crate::DiskError;
use crate::model_more::{ClusterMap, Run};
use crate::model_volume::VolumeId;

/// Downsampled bitmap of `volume` into `bins`. `Denied` unless this process is elevated.
pub fn volume_bitmap(_volume: &VolumeId, _bins: usize) -> Result<ClusterMap, DiskError> {
    Err(DiskError::Unsupported("stub"))
}

/// The volume's dirty bit (`FSCTL_IS_VOLUME_DIRTY`). Needs read access.
pub fn is_dirty(_volume: &VolumeId) -> Result<bool, DiskError> {
    Err(DiskError::Unsupported("stub"))
}

/// Extents of one file: at most `max_runs` runs and the total fragment count.
pub fn file_runs(_path: &Path, _max_runs: usize) -> Result<(Vec<Run>, u32), DiskError> {
    Err(DiskError::Unsupported("stub"))
}
