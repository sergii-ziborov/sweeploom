//! Building a past moment: the frame, its sessions, the series ending at it,
//! each process's recent history and the replayed network state.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Instant, SystemTime};

use sweeploom_core::ProcessKey;

use crate::frame::{FrameIn, sessions_of};
use crate::worker::{Want, Worker};
use crate::{Moment, NetReplay, NetSource, ProcTail, REPLAY_SPAN, Snap, TAIL_SPARK};

/// Running figures of one process over the replay span.
#[derive(Default)]
struct Acc {
    spark: VecDeque<f32>,
    sum: f64,
    n: u32,
    peak_rss: u64,
}

impl Acc {
    fn add(&mut self, cpu: f32, rss: u64) {
        if self.spark.len() == TAIL_SPARK {
            self.spark.pop_front();
        }
        self.spark.push_back(cpu);
        self.sum += f64::from(cpu);
        self.n += 1;
        self.peak_rss = self.peak_rss.max(rss);
    }

    fn finish(self) -> ProcTail {
        ProcTail {
            cpu_now: self.spark.back().copied().unwrap_or(0.0),
            avg_5m: if self.n == 0 {
                0.0
            } else {
                (self.sum / f64::from(self.n)) as f32
            },
            peak_rss: self.peak_rss,
            samples: self.n,
            spark: self.spark.into_iter().collect(),
        }
    }
}

fn accumulate(acc: &mut HashMap<ProcessKey, Acc>, keys: &HashSet<ProcessKey>, frame: &FrameIn) {
    for process in &frame.snapshot.processes {
        if keys.contains(&process.key) {
            acc.entry(process.key)
                .or_default()
                .add(process.cpu_percent, process.rss_bytes);
        }
    }
}

impl<R: NetReplay> Worker<R> {
    /// Run the newest materialize request, if any, and send the moment.
    pub(crate) fn answer(&mut self) {
        let Some(want) = self.want.take() else {
            return;
        };
        if self.error {
            return;
        }
        let started = Instant::now();
        if let Some(moment) = self.build_moment(want) {
            let ms = started.elapsed().as_millis();
            self.stats.seek_ms_last = u32::try_from(ms).unwrap_or(u32::MAX);
            let _ = self.ch.moments.send(moment);
            self.dirty = true;
        }
    }

    /// Frame times, open frame last.
    fn all_times(&self) -> Vec<SystemTime> {
        let mut times = self.store.times();
        times.extend(self.open.as_ref().map(|frame| frame.at));
        times
    }

    /// The recorded time a request lands on.
    fn resolve(&self, at: SystemTime, snap: Snap) -> Option<SystemTime> {
        let times = self.all_times();
        let last = times.len().checked_sub(1)?;
        let index = match snap {
            Snap::AtOrBefore => times.partition_point(|t| *t <= at).saturating_sub(1),
            Snap::Before => times.partition_point(|t| *t < at).saturating_sub(1),
            Snap::After => times.partition_point(|t| *t <= at).min(last),
        };
        times.get(index).copied()
    }

    fn build_moment(&mut self, want: Want) -> Option<Moment<R::Out>> {
        let target = self.resolve(want.at, want.snap)?;
        let (frame, tail) = self.store.materialize(target, self.open.as_ref())?;
        let sessions = sessions_of(&frame);
        let keys: HashSet<ProcessKey> = frame.snapshot.processes.iter().map(|p| p.key).collect();
        let from = frame.at.checked_sub(REPLAY_SPAN).unwrap_or(frame.at);
        let mut acc: HashMap<ProcessKey, Acc> = HashMap::new();
        self.replay.start();
        let replay = &mut self.replay;
        let mut visit = |seen: &FrameIn| {
            let mut sources = seen.snapshot.processes.iter().map(|p| NetSource {
                key: p.key,
                name: &p.name,
                net: &p.network,
            });
            replay.step(seen.at, &mut sources);
            accumulate(&mut acc, &keys, seen);
        };
        self.store.for_each_between(from, frame.at, &mut visit);
        if let Some(open) = self
            .open
            .as_ref()
            .filter(|open| open.at <= frame.at && open.at >= from)
        {
            visit(open);
        }
        let net = {
            let lives = self.lives.lock().ok()?;
            self.replay.finish(&|id| lives.flow_stamp(id))
        };
        let FrameIn {
            at,
            kind,
            snapshot,
            host,
            ..
        } = frame;
        Some(Moment {
            seq: want.seq,
            at,
            kind,
            snapshot,
            sessions,
            host,
            tail,
            procs: acc
                .into_iter()
                .map(|(key, acc)| (key, acc.finish()))
                .collect(),
            net,
        })
    }
}
