//! The encoded, tiered store.
//!
//! Frames are interned (`dict.rs`), delta-encoded into chunks (`tiers.rs`) and
//! kept as sampled in the fast tier or merged into five-second buckets in the slow tier.
//! The window and the memory cap evict from the old end.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;

use crate::codec::State;
use crate::convert::{intern, ns_of};
use crate::dict::Dict;
use crate::frame::FrameIn;
use crate::merge::{bucket, merge};
use crate::store::{Evicted, Store};
use crate::tiers::Chunk;
use crate::{Config, KEY_FAST, KEY_SLOW, SLOW_STEP, StoreKind, Tail};

/// The store `Config::new` picks.
pub const DEFAULT_STORE: StoreKind = StoreKind::Tiered;

/// Delta-encoded chunks in two tiers.
pub struct TieredStore {
    pub(crate) dict: Dict,
    /// Merged frames, oldest chunk first.
    pub(crate) slow: VecDeque<Chunk>,
    /// Frames as sampled, oldest chunk first.
    pub(crate) fast: VecDeque<Chunk>,
    serial: u32,
    step_ns: u64,
}

impl Default for TieredStore {
    fn default() -> Self {
        Self {
            dict: Dict::default(),
            slow: VecDeque::new(),
            fast: VecDeque::new(),
            serial: 0,
            step_ns: dur_ns(SLOW_STEP),
        }
    }
}

fn dur_ns(span: Duration) -> u64 {
    u64::try_from(span.as_nanos()).unwrap_or(u64::MAX)
}

impl TieredStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The key of a static id (for decoding).
    pub(crate) fn key_of(&self, sid: u32) -> ProcessKey {
        self.dict
            .procs
            .get(sid)
            .map_or_else(|| ProcessKey::new(0, None), |entry| entry.key)
    }

    /// Chunks held: one keyframe each.
    pub(crate) fn keyframes(&self) -> usize {
        self.slow.len() + self.fast.len()
    }

    fn push_fast(&mut self, mut state: State, serial: u32) {
        let step = self.step_ns;
        if let Some(last) = self.fast.back().and_then(Chunk::last_ns) {
            // Times only move forward inside the store, whatever the clock did.
            state.head.at_ns = state.head.at_ns.max(last + 1);
        }
        let at = state.head.at_ns;
        match self.fast.back_mut() {
            Some(chunk)
                if chunk.newest().is_some()
                    && !(chunk.len() >= KEY_FAST
                        && chunk
                            .last_ns()
                            .is_some_and(|l| bucket(l, step) != bucket(at, step))) =>
            {
                chunk.push(state, serial);
            }
            _ => {
                if let Some(chunk) = self.fast.back_mut() {
                    chunk.seal();
                }
                self.fast.push_back(Chunk::start(state, serial));
            }
        }
    }

    fn push_slow(&mut self, state: State, serial: u32) {
        match self.slow.back_mut() {
            Some(chunk) if chunk.newest().is_some() && chunk.len() < KEY_SLOW => {
                chunk.push(state, serial);
            }
            _ => {
                if let Some(chunk) = self.slow.back_mut() {
                    chunk.seal();
                }
                self.slow.push_back(Chunk::start(state, serial));
            }
        }
    }

    /// Frame indexes `skip..end` of the oldest fast chunk: whole buckets,
    /// complete, and all older than `cut`.
    fn old_buckets(&self, cut: u64) -> Option<usize> {
        let chunk = self.fast.front()?;
        let (step, len, sealed) = (self.step_ns, chunk.len(), chunk.newest().is_none());
        let (mut end, mut at) = (chunk.skip, chunk.skip);
        while at < len {
            let b = bucket(chunk.at[at], step);
            let mut next = at;
            while next < len && bucket(chunk.at[next], step) == b {
                next += 1;
            }
            if (next == len && !sealed) || chunk.at[next - 1] >= cut {
                break;
            }
            end = next;
            at = next;
        }
        (end > chunk.skip).then_some(end)
    }

    /// Merge the fast frames older than `cut` into the slow tier, a whole
    /// bucket at a time. Returns how many frames the merging removed.
    fn demote(&mut self, cut: u64) -> usize {
        let mut removed = 0;
        while let Some(end) = self.old_buckets(cut) {
            let Some(chunk) = self.fast.front() else {
                break;
            };
            let (from, step) = (chunk.skip, self.step_ns);
            let mut groups: Vec<(u64, Vec<State>, u32)> = Vec::new();
            let key_of = |sid| self.key_of(sid);
            let ok = chunk.decode(from, end - 1, &key_of, &mut |index, state| {
                let b = bucket(chunk.at[index], step);
                match groups.last_mut() {
                    Some((last, frames, serial)) if *last == b => {
                        frames.push(state.clone());
                        *serial = chunk.serial[index];
                    }
                    _ => groups.push((b, vec![state.clone()], chunk.serial[index])),
                }
            });
            let frames = end - from;
            removed += frames - groups.len();
            if ok {
                for (_, states, serial) in groups {
                    if let Some(merged) = merge(&states) {
                        self.push_slow(merged, serial);
                    }
                }
            }
            if let Some(chunk) = self.fast.front_mut() {
                chunk.skip = end;
                if chunk.spent() {
                    self.fast.pop_front();
                }
            }
        }
        removed
    }

    /// Hide every frame older than `floor`. Returns frames hidden and whether
    /// a chunk was dropped.
    fn hide_before(&mut self, floor: u64) -> (usize, bool) {
        let (mut hidden, mut dropped) = (0, false);
        for tier in [&mut self.slow, &mut self.fast] {
            while let Some(chunk) = tier.front_mut() {
                while chunk.first_ns().is_some_and(|at| at < floor) {
                    chunk.skip += 1;
                    hidden += 1;
                }
                if !chunk.spent() {
                    return (hidden, dropped);
                }
                tier.pop_front();
                dropped = true;
            }
        }
        (hidden, dropped)
    }

    /// Drop the oldest chunk. Returns its visible frames.
    fn drop_oldest(&mut self) -> usize {
        let tier = if self.slow.is_empty() {
            &mut self.fast
        } else {
            &mut self.slow
        };
        tier.pop_front()
            .map_or(0, |chunk| chunk.len() - chunk.skip.min(chunk.len()))
    }

    fn fit_cap(&mut self, cap: usize) -> usize {
        // Free the decoded state and compact the current buffers before dropping history.
        for tier in [&mut self.slow, &mut self.fast] {
            if let Some(chunk) = tier.back_mut() {
                chunk.seal();
            }
        }
        self.collect();
        if self.bytes() <= cap {
            return 0;
        }
        let mut removed = 0;
        let target = cap / 10 * 9;
        while self.keyframes() > 1 && self.bytes() > target {
            removed += self.drop_oldest();
            self.collect();
        }
        if self.bytes() > cap {
            // Even one snapshot can be bigger than the cap. Drop it and all
            // dictionary capacity rather than retaining an oversized buffer.
            removed += self.drop_oldest();
            let step = self.step_ns;
            self.clear();
            self.step_ns = step;
        }
        removed
    }

    /// Free dictionary entries no stored frame uses.
    fn collect(&mut self) {
        let floor = (self.slow.iter().chain(&self.fast))
            .filter_map(|chunk| chunk.serial.first().copied())
            .min()
            .unwrap_or(self.serial);
        self.dict.collect(floor);
    }
}

impl Store for TieredStore {
    fn record(&mut self, frame: FrameIn) {
        let serial = self.serial;
        self.serial = self.serial.wrapping_add(1);
        let state = intern(&frame, &mut self.dict, serial);
        self.push_fast(state, serial);
    }

    fn materialize(&self, at: SystemTime, open: Option<&FrameIn>) -> Option<(FrameIn, Tail)> {
        self.materialize_at(at, open)
    }

    fn for_each_between(&self, from: SystemTime, to: SystemTime, f: &mut dyn FnMut(&FrameIn)) {
        self.frames_between(from, to, f);
    }

    fn evict(&mut self, newest: SystemTime, config: &Config) -> Evicted {
        self.step_ns = dur_ns(config.slow_step);
        let newest = ns_of(newest);
        let mut out = Evicted::default();
        if config.fast_span < config.window {
            out.frames += self.demote(newest.saturating_sub(dur_ns(config.fast_span)));
        }
        let (hidden, mut dropped) = self.hide_before(newest.saturating_sub(dur_ns(config.window)));
        out.frames += hidden;
        if self.bytes() > config.cap_bytes {
            let capped = self.fit_cap(config.cap_bytes);
            out.frames += capped;
            if capped > 0 {
                out.cut_by_cap = self
                    .oldest()
                    .or_else(|| Some(crate::convert::time_of(newest)));
            }
            dropped = false;
        }
        if dropped {
            self.collect();
        }
        out
    }

    fn bytes(&self) -> usize {
        let chunks: usize = (self.slow.iter().chain(&self.fast)).map(Chunk::bytes).sum();
        chunks + self.dict.bytes()
    }

    fn times(&self) -> Vec<SystemTime> {
        self.visible_times()
    }

    fn oldest(&self) -> Option<SystemTime> {
        (self.slow.iter().chain(&self.fast))
            .find_map(Chunk::first_ns)
            .map(crate::convert::time_of)
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
}
