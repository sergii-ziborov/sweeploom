//! Reading the tiered store: finding a frame, the series before it, and the
//! walks the worker and the tests run.

use std::time::SystemTime;

use crate::Tail;
use crate::codec::Head;
use crate::convert::{expand, ns_of, time_of};
use crate::frame::FrameIn;
use crate::tiered::TieredStore;
use crate::tiers::Chunk;
use crate::walk::{NetCache, Visit};

/// Frames in the tail series.
const TAIL_FRAMES: usize = 60;

/// One frame's share of the tail.
struct Point {
    cpu: f32,
    cores: Vec<f32>,
    net: f32,
    gpu: f32,
}

impl Point {
    fn of_head(head: &Head) -> Self {
        Self {
            cpu: head.cpu as f32 / 100.0,
            cores: head.cores.iter().copied().map(f32::from).collect(),
            net: head.rx.unwrap_or(0.0) + head.tx.unwrap_or(0.0),
            gpu: head.gpu.map_or(0.0, |gpu| gpu as f32 / 100.0),
        }
    }

    fn of_frame(frame: &FrameIn) -> Self {
        Self {
            cpu: frame.snapshot.cpu.usage_percent,
            cores: frame.snapshot.cpu.cores.clone(),
            net: frame.host.rx_bps.unwrap_or(0.0) + frame.host.tx_bps.unwrap_or(0.0),
            gpu: frame.host.gpu_pct.unwrap_or(0.0),
        }
    }
}

/// The series of `points`, oldest first, as the naive store builds it.
fn tail_of(points: &[Point]) -> Tail {
    let cores = points.last().map_or(0, |point| point.cores.len());
    let mut tail = Tail {
        cores: vec![Vec::with_capacity(points.len()); cores],
        ..Tail::default()
    };
    for point in points {
        tail.cpu.push(point.cpu);
        for (index, series) in tail.cores.iter_mut().enumerate() {
            series.push(point.cores.get(index).copied().unwrap_or(0.0));
        }
        tail.net.push(point.net);
        tail.gpu.push(point.gpu);
    }
    tail
}

impl TieredStore {
    fn chunk(&self, index: usize) -> Option<&Chunk> {
        match index.checked_sub(self.slow.len()) {
            None => self.slow.get(index),
            Some(fast) => self.fast.get(fast),
        }
    }

    fn chunk_count(&self) -> usize {
        self.slow.len() + self.fast.len()
    }

    /// The newest visible frame at or before `ns`; the oldest when none is.
    fn locate(&self, ns: u64) -> Option<(usize, usize)> {
        let count = self.chunk_count();
        let found = (0..count)
            .rev()
            .find_map(|c| Some((c, self.chunk(c)?.at_or_before(ns)?)));
        found.or_else(|| {
            (0..count).find_map(|c| {
                let chunk = self.chunk(c)?;
                (!chunk.spent()).then_some((c, chunk.skip))
            })
        })
    }

    /// The newest visible frame.
    fn newest_index(&self) -> Option<(usize, usize)> {
        (0..self.chunk_count()).rev().find_map(|c| {
            let chunk = self.chunk(c)?;
            (!chunk.spent()).then(|| (c, chunk.len() - 1))
        })
    }

    /// Up to `n` tail points ending at frame `(c, i)`, oldest first.
    fn points_ending(&self, (mut c, mut upto): (usize, usize), n: usize) -> Vec<Point> {
        let mut parts: Vec<Vec<Point>> = Vec::new();
        let mut need = n;
        while let Some(chunk) = self.chunk(c) {
            if !chunk.spent() && upto >= chunk.skip {
                let from = chunk.skip.max((upto + 1).saturating_sub(need));
                let points: Vec<Point> =
                    chunk.heads(from, upto).iter().map(Point::of_head).collect();
                need = need.saturating_sub(points.len());
                parts.push(points);
            }
            if need == 0 || c == 0 {
                break;
            }
            c -= 1;
            upto = self
                .chunk(c)
                .map_or(0, |chunk| chunk.len().saturating_sub(1));
        }
        parts.into_iter().rev().flatten().collect()
    }

    pub(crate) fn materialize_at(
        &self,
        at: SystemTime,
        open: Option<&FrameIn>,
    ) -> Option<(FrameIn, Tail)> {
        let newest = self.newest_index();
        // The open frame is the newest; with nothing stored it is also the oldest.
        if let Some(open) = open
            && (open.at <= at || newest.is_none())
        {
            let mut points =
                newest.map_or_else(Vec::new, |at| self.points_ending(at, TAIL_FRAMES - 1));
            points.push(Point::of_frame(open));
            return Some((open.clone(), tail_of(&points)));
        }
        let (c, i) = self.locate(ns_of(at))?;
        let state = self.chunk(c)?.state_at(i, &|sid| self.key_of(sid))?;
        let frame = expand(&state, &self.dict)?;
        Some((frame, tail_of(&self.points_ending((c, i), TAIL_FRAMES))))
    }

    /// Visible frames with `from <= at <= to`: `(chunk, first, last)` ranges.
    fn ranges(&self, from: u64, to: u64) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        for c in 0..self.chunk_count() {
            let Some(chunk) = self.chunk(c) else { break };
            let start = chunk.skip.max(chunk.at.partition_point(|&at| at < from));
            let end = chunk.at.partition_point(|&at| at <= to);
            if start < end {
                out.push((c, start, end - 1));
            }
        }
        out
    }

    pub(crate) fn frames_between(
        &self,
        from: SystemTime,
        to: SystemTime,
        f: &mut dyn FnMut(&FrameIn),
    ) {
        let key_of = |sid| self.key_of(sid);
        for (c, first, last) in self.ranges(ns_of(from), ns_of(to)) {
            if let Some(chunk) = self.chunk(c) {
                chunk.decode(first, last, &key_of, &mut |_, state| {
                    if let Some(frame) = expand(state, &self.dict) {
                        f(&frame);
                    }
                });
            }
        }
    }

    /// The light walk of the frames with `from <= at <= to`. A chunk's first
    /// visible frame is a checkpoint boundary.
    pub(crate) fn walk(&self, from: SystemTime, to: SystemTime, visit: &mut Visit<'_>) {
        let key_of = |sid| self.key_of(sid);
        let mut cache = NetCache::default();
        for (c, first, last) in self.ranges(ns_of(from), ns_of(to)) {
            if let Some(chunk) = self.chunk(c) {
                chunk.decode(first, last, &key_of, &mut |index, state| {
                    cache.visit(state, index == chunk.skip, &self.dict, visit);
                });
            }
        }
    }

    pub(crate) fn visible_times(&self) -> Vec<SystemTime> {
        (self.slow.iter().chain(&self.fast))
            .flat_map(|chunk| chunk.at[chunk.skip.min(chunk.len())..].iter())
            .map(|&ns| time_of(ns))
            .collect()
    }
}
