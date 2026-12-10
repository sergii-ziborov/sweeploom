//! Bounded open-file sampling and the meta pass (W.4), off the UI thread.
//!
//! One batch at a time on a "sweeploom-watch-files" thread, spawned per batch.
//! Results come back on a channel that `Watch::tick` polls.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crossbeam_channel::{Receiver, TryRecvError};
use sweeploom_core::ProcessKey;
use sweeploom_procio::{Limits, Listing};

use super::allow::Identity;
use super::memory::{ExeMeta, Memory};
use super::places::Places;
use super::procs::{Proc, Procs};
use super::rules_file::Held;

/// Lists open files for `keys`, streaming each result to the sink.
pub(crate) type Runner = fn(&[ProcessKey], &Limits, &mut dyn FnMut(ProcessKey, Listing));

/// Rotation batch size and spacing.
const ROTATION_KEYS: usize = 24;
const ROTATION_EVERY: Duration = Duration::from_secs(60);
/// Hot mini-batch size and spacing.
const HOT_KEYS: usize = 4;
const HOT_EVERY: Duration = Duration::from_secs(15);
/// Lookups per meta pass.
pub(crate) const META_MAX: usize = 64;
/// `exists()` is re-checked this often.
pub(crate) const RECHECK_MS: u64 = 600_000;

/// What the meta pass should look up.
#[derive(Clone, Debug, Default)]
pub(crate) struct MetaAsk {
    /// `(canonical, real path)` of exes to stat.
    pub exes: Vec<(String, PathBuf)>,
    /// `(canonical, real path)` of folders to test for project markers.
    pub roots: Vec<(String, PathBuf)>,
}

/// One batch to run.
pub(crate) struct Job {
    /// Processes to list.
    pub keys: Vec<ProcessKey>,
    /// Bounds.
    pub limits: Limits,
    /// Hot mini-batch number, if it is one.
    pub hot: Option<u32>,
    /// Meta lookups that go first.
    pub meta: MetaAsk,
}

/// What came back.
#[derive(Debug, Default)]
pub(crate) struct Reply {
    /// Hot mini-batch number.
    pub hot: Option<u32>,
    /// Exe facts.
    pub exes: Vec<(String, ExeMeta)>,
    /// Folder â†’ inside a project.
    pub roots: Vec<(String, bool)>,
    /// Kept paths per listed process.
    pub lists: Vec<(ProcessKey, Vec<Held>)>,
    /// Counts per listed process for Watch 2: documents and removable roots, no names.
    pub extra: Vec<(ProcessKey, super::activity::Touched)>,
    /// Processes that could not be listed (denied, unsupported or gone).
    pub not_covered: usize,
}

/// Scheduling state.
pub(crate) struct Files {
    runner: Runner,
    inline: bool,
    rx: Option<Receiver<Reply>>,
    ready: Option<Reply>,
    last_rotation: Option<SystemTime>,
    last_hot: Option<SystemTime>,
    scanned: HashMap<ProcessKey, u64>,
    turn: u64,
    hot_no: u32,
    /// `(listed, not covered)` of the last batch, for the coverage line.
    pub coverage: (usize, usize),
}

impl Files {
    /// A scheduler; `inline` runs batches on the caller's thread (tests).
    pub(crate) fn new(runner: Runner, inline: bool) -> Self {
        Self {
            runner,
            inline,
            rx: None,
            ready: None,
            last_rotation: None,
            last_hot: None,
            scanned: HashMap::new(),
            turn: 0,
            hot_no: 0,
            coverage: (0, 0),
        }
    }

    /// A batch is running.
    pub(crate) fn busy(&self) -> bool {
        self.rx.is_some()
    }

    fn due(last: Option<SystemTime>, now: SystemTime, every: Duration) -> bool {
        last.is_none_or(|last| now.duration_since(last).is_ok_and(|gap| gap >= every))
    }

    /// Pick the next batch, if one is due. `alerted` are actor keys with an open file alert.
    pub(crate) fn plan(
        &mut self,
        now: SystemTime,
        procs: &Procs,
        mem: &Memory,
        alerted: &[String],
    ) -> Option<Job> {
        if self.busy() || self.ready.is_some() {
            return None;
        }
        let eligible = |proc: &&Proc| {
            !proc.system && proc.readable() && !matches!(proc.ident, Identity::Unverified)
        };
        let hot: Vec<ProcessKey> = procs
            .list
            .iter()
            .filter(eligible)
            .filter(|p| mem.hot(p.key))
            .take(HOT_KEYS)
            .map(|p| p.key)
            .collect();
        if !hot.is_empty() && Self::due(self.last_hot, now, HOT_EVERY) {
            self.last_hot = Some(now);
            self.hot_no += 1;
            let limits = Limits {
                budget: Duration::from_secs(1),
                background: true,
                ..Limits::default()
            };
            return Some(Job {
                keys: hot,
                limits,
                hot: Some(self.hot_no),
                meta: MetaAsk::default(),
            });
        }
        if !Self::due(self.last_rotation, now, ROTATION_EVERY) {
            return None;
        }
        self.last_rotation = Some(now);
        let mut keys: Vec<ProcessKey> = Vec::new();
        let add = |key: ProcessKey, keys: &mut Vec<ProcessKey>| {
            if !keys.contains(&key) && keys.len() < ROTATION_KEYS {
                keys.push(key);
            }
        };
        let live: Vec<&Proc> = procs.list.iter().filter(eligible).collect();
        for proc in live
            .iter()
            .filter(|p| alerted.contains(&p.actor_key))
            .take(4)
        {
            add(proc.key, &mut keys);
        }
        for proc in live.iter().filter(|p| p.fresh || p.odd).take(4) {
            add(proc.key, &mut keys);
        }
        let mut rest: Vec<&&Proc> = live.iter().collect();
        rest.sort_by_key(|proc| self.scanned.get(&proc.key).copied().unwrap_or(0));
        for proc in rest {
            add(proc.key, &mut keys);
        }
        self.turn += 1;
        for key in &keys {
            self.scanned.insert(*key, self.turn);
        }
        self.scanned.retain(|key, _| procs.get(*key).is_some());
        let limits = Limits {
            max_handles: 2048,
            max_items: 400,
            budget: Duration::from_secs(2),
            background: true,
        };
        (!keys.is_empty()).then_some(Job {
            keys,
            limits,
            hot: None,
            meta: MetaAsk::default(),
        })
    }

    /// Start a batch on its own thread (or inline in tests).
    pub(crate) fn start(&mut self, job: Job, places: &Places) {
        let runner = self.runner;
        let places = places.clone();
        if self.inline {
            self.ready = Some(run(job, &places, runner));
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("sweeploom-watch-files".to_owned())
            .spawn(move || {
                let _ = tx.send(run(job, &places, runner));
            });
        if spawned.is_ok() {
            self.rx = Some(rx);
        }
    }

    /// A finished batch, if any. Never blocks.
    pub(crate) fn poll(&mut self) -> Option<Reply> {
        if let Some(reply) = self.ready.take() {
            self.coverage = (reply.lists.len(), reply.not_covered);
            return Some(reply);
        }
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(reply) => {
                self.rx = None;
                self.coverage = (reply.lists.len(), reply.not_covered);
                Some(reply)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }
}

#[path = "files_meta.rs"]
mod meta;

pub(crate) use meta::run;

#[cfg(test)]
#[path = "files_job_tests.rs"]
mod tests;
