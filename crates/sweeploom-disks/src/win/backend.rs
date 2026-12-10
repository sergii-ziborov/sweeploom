//! `WinBackend`: the `DiskBackend` for Windows. Owner: D1.
//!
//! **Stub.** Every read answers `Unsupported("stub")`.

use std::sync::atomic::AtomicBool;

use crate::model::{DiskId, DiskSnapshot};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_volume::VolumeId;
use crate::{DiskBackend, DiskError};

/// Reads disks with Win32 IOCTLs, no admin.
pub struct WinBackend;

impl DiskBackend for WinBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        super::read::snapshot()
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        super::health::read(disk)
    }

    fn place(
        &self,
        _input: &SampleInput,
        _stop: &AtomicBool,
        _progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("stub"))
    }

    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        super::bitmap::volume_bitmap(volume, crate::clusters::BINS)
    }
}
