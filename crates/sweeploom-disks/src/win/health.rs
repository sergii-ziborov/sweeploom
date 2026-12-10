//! Temperature and NVMe health log without admin. Owner: D1.
//!
//! **Stub.**

use crate::DiskError;
use crate::model::DiskId;
use crate::model_more::DiskHealth;

/// Health of one disk from the storage property queries of section 5.2.
pub fn read(_disk: &DiskId) -> Result<DiskHealth, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
