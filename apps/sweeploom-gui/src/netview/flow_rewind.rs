//! Rebuilds a `FlowHistory` from recorded frames, on the timeline worker.
//!
//! Flows keep their real first-seen time and number even when they began
//! before the replay window: `finish` restamps them from the timeline's
//! lifetimes. Every result has an epoch no other history has.

use sweeploom_rewind::{FlowId, FlowStamp, NetReplay, NetSource};

use super::{FlowHistory, FlowKey, Source, next_epoch};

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
}

impl FlowHistory {
    /// Take first-seen time, number and "was already open" from the timeline,
    /// which saw the whole window. Gives the history a fresh epoch.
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
