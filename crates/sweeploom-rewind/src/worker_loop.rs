//! Notes, recording and control messages of the worker.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::TryRecvError;

use crate::frame::FrameIn;
use crate::store::Store;
use crate::worker::{ERROR_TEXT, Want, Worker};
use crate::{
    ClearReason, Control, EventKind, GAP_MIN, HostNote, MIN_STEP, NetReplay, Note, STALL_CLEAR,
    Sample, ScoreNote, SparkPoint, unix_ms,
};

/// How often Watch takes a light sample while the window is in the tray.
const TRAY_CADENCE: Duration = Duration::from_secs(30);
/// Notes kept for frames that have not arrived. A dropped sample leaves its notes behind.
const PENDING_MAX: usize = 8;

impl<R: NetReplay> Worker<R> {
    pub(crate) fn drain_notes(&mut self) {
        while let Ok(note) = self.ch.notes.try_recv() {
            match note {
                Note::Roots(roots) => self.roots = roots,
                Note::Alert(alert) => {
                    self.events.alert(&alert);
                    self.dirty = true;
                }
                Note::Score(score) => self.score_note(score),
                Note::Host(host) => self.host_note(host),
            }
        }
    }

    fn score_note(&mut self, note: ScoreNote) {
        for score in &note.scores {
            self.scores.insert(score.id, *score);
        }
        match self.open.as_mut() {
            Some(open) if open.at == note.at => {
                open.apply_scores(&note.scores);
                self.dirty = true;
            }
            Some(open) if note.at < open.at => {
                self.stats.late_notes += 1;
                self.dirty = true;
            }
            _ => {
                self.pending.scores.push(note);
                let extra = self.pending.scores.len().saturating_sub(PENDING_MAX);
                self.pending.scores.drain(..extra);
            }
        }
    }

    fn host_note(&mut self, note: HostNote) {
        match self.open.as_mut() {
            Some(open) if open.at == note.at => {
                open.host = note.host;
                if let Some(point) = self.spark.last_mut() {
                    point.net_bps =
                        note.host.rx_bps.unwrap_or(0.0) + note.host.tx_bps.unwrap_or(0.0);
                }
                self.dirty = true;
            }
            Some(open) if note.at < open.at => {
                self.stats.late_notes += 1;
                self.dirty = true;
            }
            _ => {
                self.pending.hosts.push(note);
                let extra = self.pending.hosts.len().saturating_sub(PENDING_MAX);
                self.pending.hosts.drain(..extra);
            }
        }
    }

    /// Notes that were waiting for the frame just opened. Older ones are late.
    fn take_pending(&mut self) {
        let Some(at) = self.open.as_ref().map(|frame| frame.at) else {
            return;
        };
        let scores = std::mem::take(&mut self.pending.scores);
        let hosts = std::mem::take(&mut self.pending.hosts);
        for note in scores {
            if note.at <= at {
                self.score_note(note);
            } else {
                self.pending.scores.push(note);
            }
        }
        for note in hosts {
            if note.at <= at {
                self.host_note(note);
            } else {
                self.pending.hosts.push(note);
            }
        }
    }

    /// Record one sample: seal the open frame, open this one.
    pub(crate) fn record(&mut self, sample: Sample) {
        // A sample from before a clear (a sample thread that was still running
        // when the clear was sent) must not outlive it.
        if self.error || sample.born != self.epoch.load(Ordering::Acquire) || self.thin.skip() {
            return;
        }
        let started = Instant::now();
        let at = sample.snapshot.captured_at;
        let since = |open: &Option<FrameIn>| {
            open.as_ref().and_then(|open| {
                at.duration_since(open.at)
                    .ok()
                    .map(|gap| (open.hidden, gap))
            })
        };
        // Two hidden samples further apart than the stall limit: the machine slept.
        if sample.hidden
            && since(&self.open).is_some_and(|(hidden, gap)| hidden && gap > STALL_CLEAR)
        {
            self.reset(ClearReason::Sleep);
        }
        let prev = since(&self.open);
        let replace = prev.is_some_and(|(_, gap)| gap < MIN_STEP);
        let frame = FrameIn::from_sample(sample, &self.roots, &self.scores);
        if replace {
            // A replay that stepped the replaced frame cannot go on from it.
            self.reuse.drop_all();
        } else {
            self.seal_open();
            if let Some((was_hidden, gap)) = prev {
                self.note_gap(frame.at, gap, was_hidden || frame.hidden);
            }
        }
        self.events.observe(&frame);
        if let Ok(mut lives) = self.lives.lock() {
            lives.observe(&frame);
        }
        let point = spark_point(&frame);
        match (replace, self.spark.last_mut()) {
            (true, Some(last)) => *last = point,
            _ => self.spark.push(point),
        }
        self.open = Some(frame);
        self.take_pending();
        self.dirty = true;
        self.note_record_time(started);
        self.thin.took(started.elapsed());
    }

    /// Mark "Not recorded" when the gap is long, else learn the cadence. In the
    /// tray Watch samples every 30 s, so a tray gap must exceed three of those.
    fn note_gap(&mut self, at: std::time::SystemTime, gap: Duration, tray: bool) {
        let expected = if tray { TRAY_CADENCE } else { self.cadence };
        let limit = (expected * 3).max(GAP_MIN);
        if gap > limit {
            let secs = u16::try_from(gap.as_secs()).unwrap_or(u16::MAX);
            self.events.mark(at, EventKind::Gap, "Not recorded", secs);
            self.events.forget_previous();
        } else {
            self.cadence = ((self.cadence * 3 + gap) / 4).clamp(Duration::from_secs(1), GAP_MIN);
        }
    }

    /// Move the open frame into the store, then apply window and cap.
    fn seal_open(&mut self) {
        let Some(old) = self.open.take() else {
            return;
        };
        let newest = old.at;
        self.store.record(old);
        let evicted = self.store.evict(newest, &self.config);
        if evicted.cut_by_cap.is_some() {
            self.cut_by_cap = evicted.cut_by_cap;
        }
        self.prune_side();
    }

    pub(crate) fn control(&mut self) {
        loop {
            match self.ch.control.try_recv() {
                Ok(message) => self.handle(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.stopped = true;
                    break;
                }
            }
        }
    }

    fn handle(&mut self, message: Control) {
        match message {
            Control::Configure(config) => {
                let swap = config.store != self.config.store;
                self.config = config;
                if swap {
                    self.reset(ClearReason::User);
                    self.store = crate::stores::make(config.store);
                } else if let Some(newest) = self.newest() {
                    let evicted = self.store.evict(newest, &self.config);
                    if evicted.cut_by_cap.is_some() {
                        self.cut_by_cap = evicted.cut_by_cap;
                    }
                    self.prune_side();
                }
                self.dirty = true;
            }
            Control::Materialize { seq, at, snap } => {
                self.reuse.ask(seq);
                self.want = Some(Want { seq, at, snap });
            }
            Control::Clear(reason) => self.reset(reason),
            Control::Tray { at, hidden } => {
                let text = if hidden {
                    "Window was in the tray"
                } else {
                    "Window is back"
                };
                self.events
                    .mark(at, EventKind::Tray, text, u16::from(hidden));
                self.dirty = true;
            }
            Control::Trash(value) => drop(value),
            Control::Restart => {
                self.error = false;
                if let Ok(mut shared) = self.shared.lock() {
                    if shared.error.as_deref() == Some(ERROR_TEXT) {
                        shared.error = None;
                    }
                    shared.generation += 1;
                }
            }
            Control::Stop => self.stopped = true,
            #[cfg(any(test, debug_assertions))]
            Control::Panic => std::panic::resume_unwind(Box::new("timeline test panic")),
        }
    }
}

fn spark_point(frame: &FrameIn) -> SparkPoint {
    let cpu = frame.snapshot.cpu.usage_percent.clamp(0.0, 100.0).round();
    let memory = &frame.snapshot.memory;
    let mem = if memory.total_bytes == 0 {
        0.0
    } else {
        (memory.used_bytes as f64 / memory.total_bytes as f64 * 100.0).clamp(0.0, 100.0)
    };
    SparkPoint {
        at_ms: unix_ms(frame.at),
        net_bps: frame.host.rx_bps.unwrap_or(0.0) + frame.host.tx_bps.unwrap_or(0.0),
        cpu: cpu as u8,
        mem: mem.round() as u8,
        flags: u8::from(frame.kind == crate::RecordKind::Light) | (u8::from(frame.hidden) << 1),
    }
}
