//! Diff of source, target and manifest. Owner: B1.
//!
//! **Stub.** Answers `NotBuilt`.

use std::sync::atomic::AtomicBool;

use crate::SyncError;
use crate::fs::TargetFs;
use crate::types::{Job, Plan, Roots};

/// What a run of `job` would do.
pub fn plan(
    _job: &Job,
    _roots: &Roots,
    _fs: &dyn TargetFs,
    _cancel: &AtomicBool,
) -> Result<Plan, SyncError> {
    Err(SyncError::NotBuilt)
}
