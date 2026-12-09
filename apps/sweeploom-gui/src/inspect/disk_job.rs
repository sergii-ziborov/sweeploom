//! Open-files batch job. Contract types; the worker lands with the Disk tab.
#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Instant;

use sweeploom_core::ProcessKey;

/// One member's result streamed from the worker.
pub(crate) enum DiskMsg {
    /// A member finished.
    Member(ProcessKey, sweeploom_procio::Listing),
    /// The batch finished.
    Done,
}

/// Cached listing of one member.
#[derive(Clone, Debug)]
pub(crate) struct DiskEntry {
    /// What the process has open.
    pub listing: sweeploom_procio::Listing,
    /// When it was read.
    pub at: Instant,
}

/// Disk tab data source. Cleared when the modal closes.
#[derive(Default)]
pub(crate) struct DiskJob {
    /// Latest listing per member.
    pub cache: HashMap<ProcessKey, DiskEntry>,
    /// Members done and total, while a job runs.
    pub progress: Option<(usize, usize)>,
}
