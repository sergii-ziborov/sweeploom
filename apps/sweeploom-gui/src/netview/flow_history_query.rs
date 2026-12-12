//! Read-only questions about a [`FlowHistory`].

use std::collections::HashSet;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;

use super::{BUCKET_S, FlowHistory, FlowKey, FlowRecord, WINDOW, unix_s};

impl FlowHistory {
    /// Records of the processes in `keys`, in arrival order within each slot.
    pub(crate) fn iter_scope<'a>(
        &'a self,
        keys: &'a HashSet<ProcessKey>,
    ) -> impl Iterator<Item = &'a FlowRecord> {
        self.records
            .iter()
            .filter(|record| keys.contains(&record.key.owner))
    }

    /// Every record.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &FlowRecord> {
        self.records.iter()
    }

    /// One record by identity.
    pub(crate) fn get(&self, key: &FlowKey) -> Option<&FlowRecord> {
        self.index.get(key).and_then(|&at| self.records.get(at))
    }

    /// Bytes moved since `since`, or `None` when the OS counts no bytes per flow.
    pub(crate) fn window_bytes(
        &self,
        record: &FlowRecord,
        since: SystemTime,
    ) -> Option<(u64, u64)> {
        if !self.bytes_available || (record.rx_total.is_none() && record.tx_total.is_none()) {
            return None;
        }
        let from = unix_s(since);
        let (mut rx, mut tx) = (0_u64, 0_u64);
        for tick in record
            .ticks()
            .filter(|tick| (u64::from(tick.bucket) + 1) * BUCKET_S > from)
        {
            rx += u64::from(tick.rx);
            tx += u64::from(tick.tx);
        }
        Some((rx, tx))
    }

    /// Start of the span the data covers: the later of the first sample, the
    /// window start, the newest record dropped early by the cap and the end of a sampling gap.
    pub(crate) fn covered_since(&self) -> Option<SystemTime> {
        let (started, now) = (self.started?, self.last_at?);
        let window = now.checked_sub(WINDOW).unwrap_or(started);
        [Some(started), Some(window), self.floor]
            .into_iter()
            .flatten()
            .max()
    }

    /// Time of the newest sample.
    pub(crate) fn now(&self) -> Option<SystemTime> {
        self.last_at
    }

    /// First sample ever taken.
    pub(crate) fn started(&self) -> Option<SystemTime> {
        self.started
    }

    /// Next flow number; flows numbered at or above it arrived later.
    pub(crate) fn next_no(&self) -> u32 {
        self.next_no
    }

    /// True when the OS counts bytes per connection.
    pub(crate) fn bytes_available(&self) -> bool {
        self.bytes_available
    }

    /// True when a platform cap cut some process's flow list short.
    pub(crate) fn truncated(&self) -> bool {
        self.truncated
    }

    /// Open flows and listening sockets that have not closed.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let live = self.records.iter().filter(|record| !record.is_closed());
        let listening = live.clone().filter(|record| record.is_listener()).count();
        (live.count() - listening, listening)
    }
}
