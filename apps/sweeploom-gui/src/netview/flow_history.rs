//! Flow history. Contract stub; the ring and ingest land with the Network package.
#![allow(dead_code)]

use std::net::SocketAddr;

use sweeploom_core::{NetProto, ProcessKey};
use sweeploom_process::ProcessSnapshotSet;

/// Identity of one flow across samples.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct FlowKey {
    /// Owning process.
    pub owner: ProcessKey,
    /// Protocol.
    pub proto: NetProto,
    /// Local address.
    pub local: SocketAddr,
    /// Remote address, when connected.
    pub remote: Option<SocketAddr>,
}

/// Five minutes of flows.
#[derive(Default)]
pub(crate) struct FlowHistory {
    /// Bumped on every ingest; caches key on it.
    pub epoch: u32,
}

impl FlowHistory {
    /// Fold one sample in.
    pub(crate) fn ingest(&mut self, _snapshot: &ProcessSnapshotSet) {}
}
