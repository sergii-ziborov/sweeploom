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
/// Samples further apart than this (seconds) mean sampling paused in between.
const GAP_MAX_S: f64 = 30.0;
static NEXT_EPOCH: AtomicU32 = AtomicU32::new(0);

/// One value per event that changes a history's content: every ingest, every
/// clone and every restamp. No two histories ever share an epoch, so a cache
/// keyed by it can never serve rows of other content. The counter wraps after
/// 2^32 changes: 136 years of live 1-s samples.
pub(crate) fn next_epoch() -> u32 {
    NEXT_EPOCH.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// Flows of the last five minutes.
pub(crate) struct FlowHistory {
    records: Vec<FlowRecord>,
    index: HashMap<FlowKey, usize>,
    /// Takes a fresh value from [`next_epoch`] whenever the content changes.
    pub epoch: u32,
    next_no: u32,
    bytes_available: bool,
    truncated: bool,
    started: Option<SystemTime>,
    last_at: Option<SystemTime>,
    /// Data before this is incomplete: records dropped by the cap or a sampling gap.
    floor: Option<SystemTime>,
}

impl Default for FlowHistory {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            index: HashMap::new(),
            epoch: next_epoch(),
            next_no: 1,
            bytes_available: false,
            truncated: false,
            started: None,
            last_at: None,
            floor: None,
        }
    }
}

impl Clone for FlowHistory {
    /// A copy with its own epoch: the copy and the original never collide in a cache.
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            index: self.index.clone(),
            epoch: next_epoch(),
            next_no: self.next_no,
            bytes_available: self.bytes_available,
            truncated: self.truncated,
            started: self.started,
            last_at: self.last_at,
            floor: self.floor,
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
        self.epoch = next_epoch();
        let first = self.started.is_none();
        let gap = self
            .last_at
            .and_then(|before| now.duration_since(before).ok())
            .map_or(0.0, |gap| gap.as_secs_f64());
        // After a pause the byte growth belongs to the whole gap, not to now.
        let gap = (gap <= GAP_MAX_S).then_some(gap);
        if gap.is_none() {
            self.floor = self.floor.max(Some(now));
        }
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

    /// `gap` is the time since the last sample, `None` after a pause.
    fn touch(
        &mut self,
        now: SystemTime,
        gap: Option<f64>,
        first: bool,
        source: &Source,
        flow: &NetFlow,
    ) {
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
        let (rx, tx) = match gap {
            Some(_) => (
                delta(flow.rx_bytes, record.rx_total),
                delta(flow.tx_bytes, record.tx_total),
            ),
            None => (0, 0),
        };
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
        record.last_rate = gap
            .filter(|&secs| secs > 0.0 && flow.rx_bytes.is_some())
            .map(|secs| (rx as f64 / secs, tx as f64 / secs));
        add_to_bucket(record, bucket, rx, tx);
        if rx + tx > 0 {
            record.last_traffic = Some(now);
        }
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
}

#[path = "flow_history_query.rs"]
mod query;
#[path = "flow_rewind.rs"]
mod rewind;
pub(crate) use rewind::FlowReplay;

#[path = "flow_evict.rs"]
mod evict;

#[cfg(test)]
#[path = "flow_epoch_tests.rs"]
mod epoch_tests;
#[cfg(test)]
#[path = "flow_gap_tests.rs"]
mod gap_tests;

#[cfg(test)]
#[path = "flow_history_tests.rs"]
mod tests;
