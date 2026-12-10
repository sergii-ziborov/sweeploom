//! macOS backend: `diskutil` in the full edition, `getfsstat` in the Mac App Store edition.
//! Owner: D1.
//!
//! **Stub.** Every read answers `Unsupported("stub")` until D1 lands.

use std::sync::atomic::AtomicBool;

use crate::model::{DiskId, DiskSnapshot};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_volume::VolumeId;
use crate::{DiskBackend, DiskError};

/// Reads disks on macOS.
pub struct MacBackend {
    /// Mac App Store edition: no subprocess, mounted volumes only.
    pub store: bool,
}

impl DiskBackend for MacBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        Err(DiskError::Unsupported("stub"))
    }

    fn health(&self, _disk: &DiskId) -> Result<DiskHealth, DiskError> {
        Err(DiskError::Unsupported("stub"))
    }

    fn place(
        &self,
        _input: &SampleInput,
        _stop: &AtomicBool,
        _progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("the cluster map is Windows only"))
    }

    fn bitmap(&self, _volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("the cluster map is Windows only"))
    }
}
