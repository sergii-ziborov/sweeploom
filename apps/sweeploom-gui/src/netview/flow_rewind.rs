//! Rebuilds a `FlowHistory` from recorded frames, on the timeline worker.
//!
//! Flows keep their real first-seen time and number even when they began
//! before the replay window: `finish` restamps them from the timeline's
//! lifetimes. Every result has an epoch no other history has. The worker may
//! keep copies of the state at chunk starts (`checkpoint`) and go on from
//! one later (`restore`), so a step back does not replay the whole span.

use std::any::Any;

use sweeploom_rewind::{FlowId, FlowStamp, NetReplay, NetSource};

use super::{FlowHistory, FlowKey, Source, next_epoch};

/// What one record costs in a checkpoint, for the byte budget (spec 3.8).
const RECORD_BYTES: usize = 1400;

/// Replays the frames of the 300 s before a moment into a fresh history.
#[derive(Default)]
pub(crate) struct FlowReplay {
    history: FlowHistory,
}

impl NetReplay for FlowReplay {
    type Out = FlowHistory;

    fn start(&mut self) {
        self.history = FlowHistory::default();
    }

    fn step(&mut self, at: std::time::SystemTime, procs: &mut dyn Iterator<Item = NetSource<'_>>) {
        let sources = procs.map(|process| Source {
            key: process.key,
            name: process.name,
            net: process.net,
        });
        self.history.ingest_at(at, sources);
    }

    fn finish(&mut self, stamp: &dyn Fn(&FlowId) -> Option<FlowStamp>) -> FlowHistory {
        self.history.restamp(|key| {
            stamp(&FlowId {
                owner: key.owner,
                proto: key.proto,
                local: key.local,
                remote: key.remote,
            })
        });
        self.history.clone()
    }

    fn checkpoint(&self) -> Option<(Box<dyn Any + Send>, usize)> {
        Some((Box::new(self.history.clone()), self.bytes()))
    }

    fn restore(&mut self, saved: &(dyn Any + Send)) -> bool {
        let Some(history) = saved.downcast_ref::<FlowHistory>() else {
            return false;
        };
        self.history = history.clone();
        true
    }

    fn bytes(&self) -> usize {
        self.history.records.len() * RECORD_BYTES
    }
}

impl FlowHistory {
    /// Take first-seen time, number and "was already open" from the timeline,
    /// which saw the whole window. Flows the timeline does not know keep
    /// their replay values; numbering goes on after the highest number.
    /// Gives the history a fresh epoch.
    pub(super) fn restamp(&mut self, stamp: impl Fn(&FlowKey) -> Option<FlowStamp>) {
        for record in &mut self.records {
            if let Some(found) = stamp(&record.key) {
                record.first_seen = found.first_seen;
                record.no = found.no;
                record.preexisting = found.preexisting;
            }
        }
        self.next_no = self.records.iter().map(|r| r.no).max().map_or(1, |n| n + 1);
        self.epoch = next_epoch();
    }
}

#[cfg(test)]
#[path = "flow_rewind_tests.rs"]
mod tests;
