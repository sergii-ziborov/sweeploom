//! Executing a plan. Owner: B1.
//!
//! **Stub.** Answers `NotBuilt` and writes nothing.

use std::sync::atomic::AtomicBool;

use crate::SyncError;
use crate::fs::TargetFs;
use crate::report::{RunHooks, RunReport};
use crate::types::{Job, Plan, Roots};

/// Run `plan`. Checks `cancel` between files and every 1 MiB.
pub fn run(
    _plan: &Plan,
    _job: &Job,
    _roots: &Roots,
    _fs: &dyn TargetFs,
    _hooks: &RunHooks<'_>,
    _cancel: &AtomicBool,
) -> Result<RunReport, SyncError> {
    Err(SyncError::NotBuilt)
}
