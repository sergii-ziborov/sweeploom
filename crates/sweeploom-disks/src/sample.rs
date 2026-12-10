//! Picks the files to place on the cluster map. Owner: D1.
//!
//! **Stub.** D1 walks each root (at most 40 files per folder root, 400 in all) and returns them.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::model_more::{SampleInput, SpaceClass};

/// Files to place for `input`, with their class and size. `stop` is polled while walking.
#[must_use]
pub fn collect(_input: &SampleInput, _stop: &AtomicBool) -> Vec<(PathBuf, SpaceClass, u64)> {
    Vec::new()
}
