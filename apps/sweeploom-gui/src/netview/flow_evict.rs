//! Retention of a [`FlowHistory`]: age, then the record cap.

use std::time::SystemTime;

use super::{FlowHistory, MAX_RECORDS, WINDOW};

impl FlowHistory {
    /// Closed records older than the window go; past the cap, closed ones first.
    pub(super) fn evict(&mut self, now: SystemTime) {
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
                let newest = self.floor.map_or(closed, |old| old.max(closed));
                self.floor = Some(newest);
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
}
