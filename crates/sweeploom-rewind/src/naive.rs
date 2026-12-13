//! The reference store: every frame kept whole, in a deque.

use std::collections::VecDeque;
use std::time::SystemTime;

use crate::frame::FrameIn;
use crate::store::{Evicted, Store};
use crate::{Config, Tail};

/// Frames in the tail series.
const TAIL_FRAMES: usize = 60;

/// Keeps full [`FrameIn`]s. Exact, and big: the encoded store replaces it.
#[derive(Default)]
pub struct NaiveStore {
    frames: VecDeque<FrameIn>,
    bytes: usize,
}

impl NaiveStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Store for NaiveStore {
    fn record(&mut self, frame: FrameIn) {
        self.bytes += frame.approx_bytes();
        self.frames.push_back(frame);
    }

    fn materialize(&self, at: SystemTime, open: Option<&FrameIn>) -> Option<(FrameIn, Tail)> {
        let all: Vec<&FrameIn> = self.frames.iter().chain(open).collect();
        let upto = all.partition_point(|frame| frame.at <= at).max(1);
        let window = &all[upto.saturating_sub(TAIL_FRAMES)..upto.min(all.len())];
        let target = *window.last()?;
        Some((target.clone(), tail_of(window)))
    }

    fn for_each_between(&self, from: SystemTime, to: SystemTime, f: &mut dyn FnMut(&FrameIn)) {
        let start = self.frames.partition_point(|frame| frame.at < from);
        for frame in self
            .frames
            .iter()
            .skip(start)
            .take_while(|frame| frame.at <= to)
        {
            f(frame);
        }
    }

    fn evict(&mut self, newest: SystemTime, config: &Config) -> Evicted {
        let mut out = Evicted::default();
        let floor = newest
            .checked_sub(config.window)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        while self.frames.front().is_some_and(|frame| frame.at < floor) {
            self.pop(&mut out);
        }
        if self.bytes > config.cap_bytes {
            let target = config.cap_bytes / 10 * 9;
            while self.bytes > target && self.frames.len() > 1 {
                self.pop(&mut out);
            }
            out.cut_by_cap = self.frames.front().map(|frame| frame.at);
        }
        out
    }

    fn bytes(&self) -> usize {
        self.bytes
    }

    fn times(&self) -> Vec<SystemTime> {
        self.frames.iter().map(|frame| frame.at).collect()
    }

    fn oldest(&self) -> Option<SystemTime> {
        self.frames.front().map(|frame| frame.at)
    }

    fn clear(&mut self) {
        self.frames = VecDeque::new();
        self.bytes = 0;
    }
}

impl NaiveStore {
    fn pop(&mut self, out: &mut Evicted) {
        if let Some(frame) = self.frames.pop_front() {
            self.bytes = self.bytes.saturating_sub(frame.approx_bytes());
            out.frames += 1;
        }
    }
}

/// The series of `frames`, oldest first, for the bar and the Overview tiles.
fn tail_of(frames: &[&FrameIn]) -> Tail {
    let cores = frames
        .last()
        .map_or(0, |frame| frame.snapshot.cpu.cores.len());
    let mut tail = Tail {
        cores: vec![Vec::with_capacity(frames.len()); cores],
        ..Tail::default()
    };
    for frame in frames {
        tail.cpu.push(frame.snapshot.cpu.usage_percent);
        for (index, series) in tail.cores.iter_mut().enumerate() {
            series.push(frame.snapshot.cpu.cores.get(index).copied().unwrap_or(0.0));
        }
        let host = frame.host;
        tail.net
            .push(host.rx_bps.unwrap_or(0.0) + host.tx_bps.unwrap_or(0.0));
        tail.gpu.push(host.gpu_pct.unwrap_or(0.0));
    }
    tail
}
