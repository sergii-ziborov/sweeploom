//! Five minutes of flows, folded in from every live sample.
//!
//! Retention is time based: a record that closed less than [`WINDOW`] ago is
//! kept, whatever the sample cadence. Numbers never repeat: a flow keeps the
//! `no` it got when first seen.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use sweeploom_core::{NetFlow, NetState, ProcessKey};
use sweeploom_process::ProcessSnapshotSet;

pub(crate) use super::flow_record::{BUCKET_S, FlowKey, FlowRecord, Source, bucket_of, unix_s};
use super::flow_record::{add_to_bucket, delta, new_record};

/// How long closed flows stay and how far back the graphs reach.
pub(crate) const WINDOW: Duration = Duration::from_secs(300);
/// Most records kept; closed ones go first.
pub(crate) const MAX_RECORDS: usize = 4096;
static NEXT_EPOCH: AtomicU32 = AtomicU32::new(0);

/// Flows of the last five minutes.
pub(crate) struct FlowHistory {
    records: Vec<FlowRecord>,
    index: HashMap<FlowKey, usize>,
    /// Bumped on every ingest; each history starts in its own range, so caches never go stale.
    pub epoch: u32,
    next_no: u32,
    bytes_available: bool,
    truncated: bool,
    started: Option<SystemTime>,
    last_at: Option<SystemTime>,
    evicted_open_since: Option<SystemTime>,
}

impl Default for FlowHistory {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            index: HashMap::new(),
            epoch: NEXT_EPOCH.fetch_add(1 << 20, Ordering::Relaxed),
            next_no: 1,
            bytes_available: false,
            truncated: false,
            started: None,
            last_at: None,
            evicted_open_since: None,
        }
    }
}

impl FlowHistory {
    /// Fold one sample in. O(flows).
    pub(crate) fn ingest(&mut self, snapshot: &ProcessSnapshotSet) {
        let sources = snapshot.processes.iter().map(|process| Source {
            key: process.key,
            name: &process.name,
            net: &process.network,
        });
        self.ingest_at(snapshot.captured_at, sources);
    }

    /// Fold the sockets of every process, sampled at `now`.
    pub(crate) fn ingest_at<'a>(
        &mut self,
        now: SystemTime,
        sources: impl Iterator<Item = Source<'a>>,
    ) {
        self.epoch = self.epoch.wrapping_add(1);
        let first = self.started.is_none();
        let gap = self
            .last_at
            .and_then(|before| now.duration_since(before).ok())
            .map_or(0.0, |gap| gap.as_secs_f64());
        self.started.get_or_insert(now);
        let mut present = HashSet::new();
        let mut read = HashSet::new();
        self.bytes_available = false;
        self.truncated = false;
        for source in sources {
            present.insert(source.key);
            self.bytes_available |= source.net.byte_rate_available;
            self.truncated |= source.net.flows_truncated;
            if source.key.pid == 0 || !source.net.connections_available {
                continue;
            }
            read.insert(source.key);
            for flow in &source.net.flows {
                if flow.remote.is_some() || matches!(flow.state, NetState::Listen | NetState::Bound)
                {
                    self.touch(now, gap, first, &source, flow);
                }
            }
        }
        self.close_unseen(now, &present, &read);
        self.last_at = Some(now);
        self.evict(now);
    }

    fn touch(&mut self, now: SystemTime, gap: f64, first: bool, source: &Source, flow: &NetFlow) {
        let key = FlowKey {
            owner: source.key,
            proto: flow.proto,
            local: flow.local,
            remote: flow.remote,
        };
        let bucket = bucket_of(now);
        let at = match self.index.get(&key) {
            Some(&at) => at,
            None => {
                let no = self.next_no;
                self.next_no += 1;
                let at = self.records.len();
                self.records
                    .push(new_record(no, key, source, flow, now, first, bucket));
                self.index.insert(key, at);
                at
            }
        };
        let epoch = self.epoch;
        let record = &mut self.records[at];
        if record.seen_epoch == epoch {
            return;
        }
        let rx = delta(flow.rx_bytes, record.rx_total);
        let tx = delta(flow.tx_bytes, record.tx_total);
        if record.state != flow.state || record.is_closed() {
            record.state_since = now;
        }
        record.seen_epoch = epoch;
        record.state = flow.state;
        record.closed_at = None;
        record.last_seen = now;
        if record.host != flow.host {
            record.host.clone_from(&flow.host);
        }
        record.link.clone_from(&flow.link);
        record.rx_total = flow.rx_bytes.or(record.rx_total);
        record.tx_total = flow.tx_bytes.or(record.tx_total);
        record.last_rate =
            (gap > 0.0 && flow.rx_bytes.is_some()).then(|| (rx as f64 / gap, tx as f64 / gap));
        add_to_bucket(record, bucket, rx, tx);
    }

    fn close_unseen(
        &mut self,
        now: SystemTime,
        present: &HashSet<ProcessKey>,
        read: &HashSet<ProcessKey>,
    ) {
        let epoch = self.epoch;
        for record in &mut self.records {
            let still_unknown =
                present.contains(&record.key.owner) && !read.contains(&record.key.owner);
            if record.seen_epoch != epoch && !record.is_closed() && !still_unknown {
                record.closed_at = Some(now);
                record.state = NetState::Closed;
                record.state_since = now;
                record.last_rate = None;
            }
        }
    }

    /// Closed records older than the window go; past the cap, closed ones first.
    fn evict(&mut self, now: SystemTime) {
        let stale: Vec<usize> = (0..self.records.len())
            .filter(|&at| {
                self.records[at]
                    .closed_at
                    .is_some_and(|closed| now.duration_since(closed).is_ok_and(|age| age > WINDOW))
            })
            .collect();
        self.remove_all(stale);
        if self.records.len() <= MAX_RECORDS {
            return;
        }
        let excess = self.records.len() - MAX_RECORDS;
        let mut order: Vec<usize> = (0..self.records.len()).collect();
        order.sort_by_key(|&at| {
            let record = &self.records[at];
            (
                record.closed_at.is_none(),
                record.closed_at.unwrap_or(record.last_seen),
            )
        });
        order.truncate(excess);
        for &at in &order {
            if let Some(closed) = self.records[at].closed_at {
                let newest = self
                    .evicted_open_since
                    .map_or(closed, |old| old.max(closed));
                self.evicted_open_since = Some(newest);
            }
        }
        self.remove_all(order);
    }

    fn remove_all(&mut self, mut positions: Vec<usize>) {
        positions.sort_unstable_by(|a, b| b.cmp(a));
        for at in positions {
            let gone = self.records.swap_remove(at);
            self.index.remove(&gone.key);
            if let Some(moved) = self.records.get(at) {
                self.index.insert(moved.key, at);
            }
        }
    }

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
    /// window start and the newest record dropped early by the cap.
    pub(crate) fn covered_since(&self) -> Option<SystemTime> {
        let (started, now) = (self.started?, self.last_at?);
        let window = now.checked_sub(WINDOW).unwrap_or(started);
        [Some(started), Some(window), self.evicted_open_since]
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

    /// Open connections and listening sockets that have not closed.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let live = self.records.iter().filter(|record| !record.is_closed());
        let open = live
            .clone()
            .filter(|record| record.key.remote.is_some())
            .count();
        (open, live.count() - open)
    }
}

#[cfg(test)]
#[path = "flow_history_tests.rs"]
mod tests;
