//! The worker: state, the loop of one pass, publishing and clearing.
//!
//! One pass drains notes, records samples (draining notes again before each,
//! so a note always reaches its frame before the next sample seals it),
//! handles control messages, answers the newest materialize request and
//! publishes. See `worker_loop.rs` for recording and `worker_moment.rs` for
//! building a past moment.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, Select, Sender};
use sweeploom_session::AttributionRoots;

use crate::events::EventLog;
use crate::frame::{FrameIn, LastScores};
use crate::handle::Pump;
use crate::lifetimes::Lifetimes;
use crate::publish::ChunkBuf;
use crate::store::Store;
use crate::stores::Stores;
use crate::worker_replay::{Reuse, Thin};
use crate::{
    ClearReason, Config, Control, EventKind, HostNote, Moment, NetReplay, Note, Sample, ScoreNote,
    Shared, SparkPoint, Stats, unix_ms,
};

/// Text of `Shared::error`. No process data.
pub(crate) const ERROR_TEXT: &str = "Timeline stopped after an internal error";

/// The worker's ends of the channels.
pub(crate) struct Channels<N> {
    pub samples: Receiver<Sample>,
    pub notes: Receiver<Note>,
    pub control: Receiver<Control>,
    pub moments: Sender<Moment<N>>,
}

/// What the worker shares with the handle: published state, lifetimes, the
/// dropped-sample count and the clear count.
pub(crate) type Arcs = (
    Arc<Mutex<Shared>>,
    Arc<Mutex<Lifetimes>>,
    Arc<AtomicU64>,
    Arc<AtomicU64>,
);

/// A materialize request waiting to run.
#[derive(Clone, Copy)]
pub(crate) struct Want {
    pub seq: u64,
    pub at: SystemTime,
    pub snap: crate::Snap,
}

/// Notes whose frame has not been recorded yet.
#[derive(Default)]
pub(crate) struct Pending {
    pub scores: Vec<ScoreNote>,
    pub hosts: Vec<HostNote>,
}

/// Everything the worker thread owns.
pub(crate) struct Worker<R: NetReplay> {
    pub ch: Channels<R::Out>,
    pub shared: Arc<Mutex<Shared>>,
    pub lives: Arc<Mutex<Lifetimes>>,
    pub dropped: Arc<AtomicU64>,
    /// Clears sent so far; see `Tap`.
    pub epoch: Arc<AtomicU64>,
    pub config: Config,
    pub store: Stores,
    pub open: Option<FrameIn>,
    pub roots: Arc<AttributionRoots>,
    pub scores: LastScores,
    pub pending: Pending,
    pub events: EventLog,
    pub spark: ChunkBuf<SparkPoint>,
    pub replay: R,
    pub reuse: Reuse,
    pub thin: Thin,
    pub stats: Stats,
    pub record_us: VecDeque<u32>,
    pub cadence: Duration,
    pub cut_by_cap: Option<SystemTime>,
    pub want: Option<Want>,
    pub error: bool,
    pub stopped: bool,
    pub dirty: bool,
}

impl<R: NetReplay> Worker<R> {
    pub(crate) fn new(
        config: Config,
        replay: R,
        ch: Channels<R::Out>,
        (shared, lives, dropped, epoch): Arcs,
    ) -> Self {
        Self {
            ch,
            shared,
            lives,
            dropped,
            epoch,
            store: crate::stores::make(config.store),
            config,
            open: None,
            roots: Arc::new(AttributionRoots::default()),
            scores: LastScores::new(),
            pending: Pending::default(),
            events: EventLog::new(),
            spark: ChunkBuf::new(64),
            replay,
            reuse: Reuse::default(),
            thin: Thin::default(),
            stats: Stats::default(),
            record_us: VecDeque::new(),
            cadence: Duration::from_secs(5),
            cut_by_cap: None,
            want: None,
            error: false,
            stopped: false,
            dirty: true,
        }
    }

    /// One pass of the loop. False once the worker should stop.
    pub(crate) fn pass(&mut self) -> bool {
        self.drain_notes();
        while let Ok(sample) = self.ch.samples.try_recv() {
            self.drain_notes();
            self.record(sample);
        }
        self.control();
        self.answer();
        if self.reuse.idle() {
            self.replay.start();
            self.dirty = true;
        }
        self.publish();
        !self.stopped
    }

    fn safe_pass(&mut self) -> bool {
        if let Ok(keep) = catch_unwind(AssertUnwindSafe(|| self.pass())) {
            keep
        } else {
            self.fail();
            !self.stopped
        }
    }

    /// The thread body.
    pub(crate) fn run(mut self) {
        while self.safe_pass() {
            let mut select = Select::new();
            select.recv(&self.ch.samples);
            select.recv(&self.ch.notes);
            select.recv(&self.ch.control);
            let _ = select.ready_timeout(Duration::from_secs(1));
        }
    }

    /// A panic in message handling: reset, say so, and wait for Restart.
    fn fail(&mut self) {
        self.reset(ClearReason::Error);
        self.error = true;
        self.publish();
        if let Ok(mut shared) = self.shared.lock() {
            shared.error = Some(ERROR_TEXT.to_owned());
        }
    }

    /// Drop every frame, event and lifetime and release the memory.
    pub(crate) fn reset(&mut self, reason: ClearReason) {
        self.store.clear();
        self.open = None;
        self.scores = LastScores::new();
        self.pending = Pending::default();
        self.events.clear();
        self.spark.clear();
        self.cut_by_cap = None;
        self.cadence = Duration::from_secs(5);
        self.record_us.clear();
        self.want = None;
        self.reuse.drop_all();
        self.thin = Thin::default();
        self.replay.start();
        if let Ok(mut lives) = self.lives.lock() {
            lives.clear();
        }
        if reason != ClearReason::Error {
            self.events
                .mark(SystemTime::now(), EventKind::Cleared, reason.label(), 1);
        }
        self.dirty = true;
    }

    /// Estimated bytes of events, spark and lifetimes next to the frames.
    fn side_bytes(&self) -> usize {
        let lives = self.lives.lock().map_or(0, |lives| lives.bytes());
        self.events.buf().len() * 128 + self.spark.len() * 16 + lives
    }

    /// Oldest frame time, open frame included.
    pub(crate) fn oldest(&self) -> Option<SystemTime> {
        self.store
            .oldest()
            .or_else(|| self.open.as_ref().map(|f| f.at))
    }

    /// Newest frame time, open frame included.
    pub(crate) fn newest(&self) -> Option<SystemTime> {
        self.open.as_ref().map(|frame| frame.at)
    }

    fn publish(&mut self) {
        let dropped = self.dropped.load(Ordering::Relaxed);
        if !self.dirty && dropped == self.stats.dropped {
            return;
        }
        self.dirty = false;
        self.stats.dropped = dropped;
        self.stats.bytes = self.store.bytes() + self.side_bytes();
        self.stats.transient_bytes = self.open.as_ref().map_or(0, FrameIn::approx_bytes)
            + self.reuse.bytes()
            + self.replay.bytes();
        self.stats.frames = self.store.times().len() + usize::from(self.open.is_some());
        self.stats.keyframes = self.store.keyframes();
        self.stats.thinned = self.thin.on;
        let spark = self.spark.published();
        let events = self.events.buf().published();
        let newest = self.newest();
        let oldest = self.oldest();
        let fast_from = newest.map(|at| {
            at.checked_sub(self.config.fast_span.min(self.config.window))
                .unwrap_or(at)
        });
        let cut = self
            .cut_by_cap
            .filter(|cut| oldest.is_some_and(|o| o <= *cut));
        if let Ok(mut shared) = self.shared.lock() {
            shared.spark = spark;
            shared.events = events;
            shared.oldest = oldest;
            shared.newest = newest;
            shared.fast_from = fast_from;
            shared.cut_by_cap = cut;
            shared.stats = self.stats;
            shared.generation += 1;
        }
    }

    pub(crate) fn note_record_time(&mut self, started: Instant) {
        let us = u32::try_from(started.elapsed().as_micros()).unwrap_or(u32::MAX);
        if self.record_us.len() == 64 {
            self.record_us.pop_front();
        }
        self.record_us.push_back(us);
        let mut sorted: Vec<u32> = self.record_us.iter().copied().collect();
        sorted.sort_unstable();
        let at = (sorted.len() * 95).div_ceil(100).saturating_sub(1);
        self.stats.record_us_p95 = sorted.get(at).copied().unwrap_or(0);
    }

    /// Unix ms of the oldest kept frame, for pruning the side lists.
    pub(crate) fn prune_side(&mut self) {
        let Some(oldest) = self.oldest() else {
            return;
        };
        self.events.prune_before(unix_ms(oldest));
        self.spark.drop_before(unix_ms(oldest));
        if let Ok(mut lives) = self.lives.lock() {
            lives.prune(oldest);
        }
    }
}

impl<R: NetReplay> Pump for Worker<R> {
    fn pump(&mut self) {
        self.safe_pass();
    }
}
