//! Bounded observed history. SweepLoom never claims history from before it started.

#![cfg_attr(not(test), warn(missing_docs))]

pub mod ringfile;
mod rings;
mod store;
mod summary;
pub mod tiered;

use sweeploom_core::ProcessKey;

pub use rings::{peak_rss, spark_tail, summarize_rings};
pub use store::HistoryStore;
pub use summary::{CpuSummary, RssSummary, fold_recent, fold_rings, summarize_cpu, summarize_rss};

/// One CPU and memory sample in a ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Unix ms when sampled.
    pub at_unix_ms: u64,
    /// CPU percent.
    pub cpu_percent: f32,
    /// RSS.
    pub rss_bytes: u64,
}

/// Disk bytes one process moved between two samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoSample {
    /// Unix ms when sampled.
    pub at_unix_ms: u64,
    /// Bytes read since the previous sample.
    pub read: u64,
    /// Bytes written since the previous sample.
    pub write: u64,
}

/// Slots in [`ProcessHistory::io`]: five minutes at the 1 s cadence.
pub const IO_RING_CAP: usize = 300;

/// Fixed-size ring buffer.
#[derive(Clone, Debug)]
pub struct Ring<T> {
    slots: Vec<T>,
    cap: usize,
    next: usize,
    len: usize,
}

impl<T: Copy> Ring<T> {
    /// Create a ring with `cap` slots.
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            slots: Vec::with_capacity(cap),
            cap: cap.max(1),
            next: 0,
            len: 0,
        }
    }

    /// Push, dropping the oldest sample when full.
    pub fn push(&mut self, value: T) {
        if self.slots.len() < self.cap {
            self.slots.push(value);
            self.len += 1;
            self.next = self.len % self.cap;
            return;
        }
        self.slots[self.next] = value;
        self.next = (self.next + 1) % self.cap;
        self.len = self.cap;
    }

    /// Number of stored samples.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// True when empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Sample `back` steps from the newest. `0` is the latest sample.
    #[must_use]
    pub fn recent(&self, back: usize) -> Option<&T> {
        if back >= self.len || self.cap == 0 {
            return None;
        }
        let index = (self.next + self.cap - 1 - back) % self.cap;
        self.slots.get(index)
    }

    /// Samples oldest-first, without cloning the ring.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + '_ {
        // `slots.len() == len` and `next == len % cap`, so `slots[next..]` is
        // empty until the ring wraps and then holds the oldest samples.
        let split = self.next.min(self.slots.len());
        self.slots[split..].iter().chain(self.slots[..split].iter())
    }

    /// Samples oldest-first. Empty when SweepLoom has not observed this key.
    #[must_use]
    pub fn chrono(&self) -> Vec<T> {
        if self.slots.len() < self.cap {
            return self.slots.clone();
        }
        let mut out = Vec::with_capacity(self.cap);
        out.extend_from_slice(&self.slots[self.next..]);
        out.extend_from_slice(&self.slots[..self.next]);
        out
    }
}

/// Per-process rings. History starts at first observation.
#[derive(Clone, Debug)]
pub struct ProcessHistory {
    /// Process key.
    pub key: ProcessKey,
    /// ~1s samples, 10 minutes.
    pub fast: Ring<Sample>,
    /// ~1m samples, 1 hour.
    pub slow: Ring<Sample>,
    /// Per-sample disk byte deltas, newest [`IO_RING_CAP`] samples.
    pub io: Ring<IoSample>,
    slow_at_ms: u64,
}

impl ProcessHistory {
    /// New history for a process.
    #[must_use]
    pub fn new(key: ProcessKey) -> Self {
        Self {
            key,
            fast: Ring::new(600),
            slow: Ring::new(60),
            io: Ring::new(IO_RING_CAP),
            slow_at_ms: 0,
        }
    }

    /// Record one sample. The slow ring keeps at most one point per minute.
    pub(crate) fn push(&mut self, sample: Sample, io: IoSample) {
        self.fast.push(sample);
        self.io.push(io);
        if self.slow.is_empty() || sample.at_unix_ms.saturating_sub(self.slow_at_ms) >= 60_000 {
            self.slow.push(sample);
            self.slow_at_ms = sample.at_unix_ms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_drops_oldest() {
        let mut ring = Ring::new(3);
        ring.push(1);
        ring.push(2);
        ring.push(3);
        ring.push(4);
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.recent(0), Some(&4));
        assert_eq!(ring.recent(2), Some(&2));
        assert_eq!(ring.chrono(), vec![2, 3, 4]);
    }

    #[test]
    fn iter_is_oldest_first_before_and_after_wrapping() {
        let mut ring = Ring::new(3);
        assert_eq!(ring.iter().count(), 0);
        ring.push(1);
        ring.push(2);
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), vec![1, 2]);
        ring.push(3);
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3]);
        for value in 4..=7 {
            ring.push(value);
            assert_eq!(ring.iter().copied().collect::<Vec<_>>(), ring.chrono());
        }
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), vec![5, 6, 7]);
        assert_eq!(ring.iter().next_back(), ring.recent(0));
    }
}
