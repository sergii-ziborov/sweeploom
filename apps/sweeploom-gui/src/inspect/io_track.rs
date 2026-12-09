//! I/O probe fed by live samples while the modal is open. Contract stub.
#![allow(dead_code)]

use sweeploom_process::ProcessSnapshotSet;

/// Per-process I/O rings for the Disk tab graph.
#[derive(Default)]
pub(crate) struct IoTrack;

impl IoTrack {
    /// Feed one live sample.
    pub(crate) fn on_sample(&mut self, _snapshot: &ProcessSnapshotSet) {}
}
