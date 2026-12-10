//! Linux backend: sysfs and `lsblk`, read-only. Owner: D1.
//!
//! **Stub.** Every read answers `Unsupported("stub")` until D1 lands.

use std::sync::atomic::AtomicBool;

use crate::model::{DiskId, DiskSnapshot};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_volume::VolumeId;
use crate::{DiskBackend, DiskError};

/// Reads disks from `/sys/block` and `lsblk`.
pub struct LinuxBackend;

impl DiskBackend for LinuxBackend {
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
