//! I/O probe fed by live samples while the modal is open.
//!
//! One thread reads cumulative counters for the keys in scope; the UI keeps a
//! five-minute run of aggregated totals and derives rates from neighbours.

use std::collections::VecDeque;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_history::HistoryStore;
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_procio::{Access, IoTotals};

use super::io_series::{self, Sample, Series};

/// What the probe returned for each key.
pub(crate) type Probe = Vec<(ProcessKey, Result<IoTotals, Access>)>;
type Runner = Arc<dyn Fn(&[ProcessKey]) -> Probe + Send + Sync>;
/// Shown in place of the I/O tiles in the App Store edition, which never probes.
const STORE_NOTE: &str =
    "Disk I/O counters need the full edition. The App Sandbox hides other apps' processes.";

/// What the tiles show.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum IoState {
    /// No probe has answered yet.
    Loading,
    /// Totals, and rates once two probes exist.
    Ready {
        read_total: u64,
        write_total: u64,
        rates: Option<(f64, f64)>,
        unreadable: usize,
        count: usize,
    },
    /// Every key refused; the sentence says why.
    NotReadable(String),
}

struct Point {
    at: Instant,
    read: u64,
    write: u64,
}

struct Worker {
    jobs: Sender<Vec<ProcessKey>>,
    done: Receiver<(Vec<ProcessKey>, Probe)>,
    _thread: JoinHandle<()>,
}

/// Per-scope I/O counters for the Disk tab.
pub(crate) struct IoTrack {
    runner: Runner,
    store: bool,
    worker: Option<Worker>,
    ctx: Option<egui::Context>,
    scope: Vec<ProcessKey>,
    ok_keys: Vec<ProcessKey>,
    points: VecDeque<Point>,
    latest: Probe,
    busy: bool,
}

impl Default for IoTrack {
    fn default() -> Self {
        Self::with_runner(
            Arc::new(sweeploom_procio::io_totals_many),
            crate::edition::STORE,
        )
    }
}

impl IoTrack {
    /// A probe with its own reader, for tests and fixtures.
    pub(super) fn with_runner(runner: Runner, store: bool) -> Self {
        Self {
            runner,
            store,
            worker: None,
            ctx: None,
            scope: Vec::new(),
            ok_keys: Vec::new(),
            points: VecDeque::new(),
            latest: Vec::new(),
            busy: false,
        }
    }

    /// Remember the context so the worker can wake the UI.
    pub(super) fn set_ctx(&mut self, ctx: &egui::Context) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
    }

    /// Follow the keys in scope. A new scope starts a fresh run and probes at once.
    pub(super) fn sync_scope(&mut self, keys: &[ProcessKey]) {
        if self.scope == keys {
            return;
        }
        self.scope = keys.to_vec();
        self.points.clear();
        self.ok_keys.clear();
        self.latest.clear();
        self.probe();
    }

    /// Feed one live sample: probe the current scope again.
    pub(crate) fn on_sample(&mut self, _snapshot: &ProcessSnapshotSet) {
        self.probe();
    }

    fn probe(&mut self) {
        if self.store || self.busy || self.scope.is_empty() {
            return;
        }
        if self.worker.is_none() {
            self.worker = self.start();
        }
        if let Some(worker) = &self.worker
            && worker.jobs.send(self.scope.clone()).is_ok()
        {
            self.busy = true;
        }
    }

    fn start(&self) -> Option<Worker> {
        let (jobs, job_rx) = crossbeam_channel::unbounded::<Vec<ProcessKey>>();
        let (done_tx, done) = crossbeam_channel::unbounded();
        let runner = Arc::clone(&self.runner);
        let ctx = self.ctx.clone();
        let thread = std::thread::Builder::new()
            .name("sweeploom-procio-io".into())
            .spawn(move || {
                while let Ok(keys) = job_rx.recv() {
                    let probe = runner(&keys);
                    if done_tx.send((keys, probe)).is_err() {
                        return;
                    }
                    if let Some(ctx) = &ctx {
                        ctx.request_repaint();
                    }
                }
            })
            .ok()?;
        Some(Worker {
            jobs,
            done,
            _thread: thread,
        })
    }

    /// Take answers that arrived since the last frame.
    pub(super) fn poll(&mut self, now: Instant) {
        let Some(worker) = &self.worker else {
            return;
        };
        let answers: Vec<_> = worker.done.try_iter().collect();
        for (keys, probe) in answers {
            self.busy = false;
            if keys == self.scope {
                self.absorb(probe, now);
            }
        }
    }

    fn absorb(&mut self, probe: Probe, now: Instant) {
        let mut ok: Vec<ProcessKey> = Vec::new();
        let (mut read, mut write) = (0_u64, 0_u64);
        for (key, result) in &probe {
            if let Ok(totals) = result {
                ok.push(*key);
                read = read.saturating_add(totals.read_bytes);
                write = write.saturating_add(totals.write_bytes);
            }
        }
        if ok != self.ok_keys {
            // A member joined or left: its totals would read as a burst.
            self.points.clear();
            self.ok_keys = ok;
        }
        if !self.ok_keys.is_empty() {
            self.points.push_back(Point {
                at: now,
                read,
                write,
            });
        }
        let keep = Duration::from_secs_f64(io_series::WINDOW_S + 30.0);
        while self
            .points
            .front()
            .is_some_and(|point| now.saturating_duration_since(point.at) > keep)
        {
            self.points.pop_front();
        }
        self.latest = probe;
    }

    /// Totals and latest rates for the tiles.
    pub(super) fn state(&self) -> IoState {
        if self.store {
            return IoState::NotReadable(STORE_NOTE.to_owned());
        }
        if self.latest.is_empty() {
            return IoState::Loading;
        }
        let Some(last) = self.points.back() else {
            return IoState::NotReadable(not_readable(&self.latest));
        };
        let rates = self
            .samples(last.at)
            .windows(2)
            .last()
            .and_then(|pair| io_series::probe_rates(pair).first().copied())
            .map(|rate| (rate.read, rate.write));
        IoState::Ready {
            read_total: last.read,
            write_total: last.write,
            rates,
            unreadable: self.latest.len() - self.ok_keys.len(),
            count: self.latest.len(),
        }
    }

    fn samples(&self, now: Instant) -> Vec<Sample> {
        self.points
            .iter()
            .map(|point| Sample {
                age: now.saturating_duration_since(point.at).as_secs_f64(),
                read: point.read,
                write: point.write,
            })
            .collect()
    }

    /// True when the sampler could read every readable key, so history is real.
    pub(super) fn history_ok(&self) -> bool {
        let readable = self.latest.iter().filter_map(|(_, r)| r.as_ref().ok());
        let mut any = false;
        for totals in readable {
            if !totals.history_ok {
                return false;
            }
            any = true;
        }
        any
    }

    /// Graph columns: history before the modal opened, probe rates after.
    pub(super) fn series(&self, history: &HistoryStore, now: Instant, now_ms: u64) -> Series {
        let probe = io_series::probe_rates(&self.samples(now));
        let past = if self.history_ok() {
            io_series::history_rates(history, &self.scope, now_ms)
        } else {
            Vec::new()
        };
        io_series::resample(&io_series::merge(past, probe), 120)
    }

    /// Seed a readable answer, for shots and tests.
    #[cfg(any(test, debug_assertions))]
    pub(super) fn inject(&mut self, probe: Probe, now: Instant) {
        let keys: Vec<ProcessKey> = probe.iter().map(|(key, _)| *key).collect();
        if self.scope != keys {
            self.scope = keys;
            self.points.clear();
        }
        self.absorb(probe, now);
    }
}

/// One sentence naming why nothing could be read.
fn not_readable(probe: &Probe) -> String {
    let access = probe.iter().find_map(|(_, result)| result.as_ref().err());
    let ended = if cfg!(windows) { 87 } else { 3 };
    match access {
        Some(Access::Protected) => "The OS protects this process; its I/O counters can't be read.",
        Some(Access::Elevated) => {
            "This process runs as administrator; its I/O counters can't be read."
        }
        Some(Access::OtherUser) => {
            "This process belongs to another user; its I/O counters can't be read."
        }
        Some(Access::Other(code)) if *code == ended => "This process has ended.",
        _ => "The OS refused to give SweepLoom this process's I/O counters.",
    }
    .to_owned()
}
