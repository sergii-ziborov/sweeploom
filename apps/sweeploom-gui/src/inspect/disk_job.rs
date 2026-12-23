//! Open-files batch job: one in flight, first run when the Disk tab shows,
//! then every five seconds. Results stream in member by member.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_procio::{Limits, Listing};

/// Shown instead of a listing in the App Store edition.
pub(super) const STORE_NOTE: &str =
    "Open files need the full edition. The App Sandbox hides other apps' files.";
/// Pause between two finished jobs while the tab stays open.
const CADENCE: Duration = Duration::from_secs(5);
/// Members listed per job when a session is in scope.
pub(super) const MAX_MEMBERS: usize = 32;

/// One member's result streamed from the worker.
pub(crate) enum DiskMsg {
    /// A member finished.
    Member(ProcessKey, Listing),
    /// The batch finished.
    Done,
}

/// Cached listing of one member.
#[derive(Clone, Debug)]
pub(crate) struct DiskEntry {
    /// What the process has open.
    pub listing: Listing,
    /// When it was read.
    pub at: Instant,
}

/// Worker body. Sends every member, then `Done`.
type Runner = Arc<dyn Fn(Vec<ProcessKey>, Limits, Sender<DiskMsg>) + Send + Sync>;

/// Disk tab data source. Cleared when the modal closes.
pub(crate) struct DiskJob {
    rx: Option<Receiver<DiskMsg>>,
    asked: Vec<ProcessKey>,
    /// Latest listing per member.
    pub cache: HashMap<ProcessKey, DiskEntry>,
    /// Paths found by the batch currently in flight, deduplicated across members.
    batch_paths: HashSet<PathBuf>,
    /// `(batches seen, completed batches)` for every path ever observed.
    observations: HashMap<PathBuf, (u32, u32)>,
    refreshes: u32,
    /// Members done and total, while a job runs.
    pub progress: Option<(usize, usize)>,
    next_due: Option<Instant>,
    runner: Runner,
    store: bool,
    #[cfg(test)]
    pub spawns: u32,
}

impl Default for DiskJob {
    fn default() -> Self {
        Self::with_runner(Arc::new(run_real), crate::edition::STORE)
    }
}

fn run_real(keys: Vec<ProcessKey>, limits: Limits, tx: Sender<DiskMsg>) {
    sweeploom_procio::open_files_many(&keys, &limits, &mut |key, listing| {
        let _ = tx.send(DiskMsg::Member(key, listing));
    });
    let _ = tx.send(DiskMsg::Done);
}

impl DiskJob {
    /// A job with its own worker body, for tests and fixtures.
    pub(super) fn with_runner(runner: Runner, store: bool) -> Self {
        Self {
            rx: None,
            asked: Vec::new(),
            cache: HashMap::new(),
            batch_paths: HashSet::new(),
            observations: HashMap::new(),
            refreshes: 0,
            progress: None,
            next_due: None,
            runner,
            store,
            #[cfg(test)]
            spawns: 0,
        }
    }

    /// True while a worker runs.
    pub(super) fn in_flight(&self) -> bool {
        self.rx.is_some()
    }

    /// True when some of keys have no listing yet.
    pub(super) fn lacks(&self, keys: &[ProcessKey]) -> bool {
        keys.iter().any(|key| !self.cache.contains_key(key))
    }

    /// Read again on the next frame.
    pub(super) fn refresh(&mut self) {
        self.next_due = None;
    }

    /// Seed a listing and keep it until the tab is closed.
    #[cfg(debug_assertions)]
    pub(super) fn inject(&mut self, key: ProcessKey, entry: DiskEntry) {
        self.next_due = Some(entry.at + Duration::from_secs(3600));
        self.cache.insert(key, entry);
    }

    /// Age of the oldest listing among `keys`.
    pub(super) fn age(&self, keys: &[ProcessKey], now: Instant) -> Option<Duration> {
        keys.iter()
            .filter_map(|key| self.cache.get(key))
            .map(|entry| now.saturating_duration_since(entry.at))
            .max()
    }

    /// Take finished members. Cheap when idle.
    pub(super) fn poll(&mut self, now: Instant) {
        let Some(rx) = self.rx.clone() else {
            return;
        };
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(DiskMsg::Member(key, listing)) => self.accept(key, listing, now),
                Ok(DiskMsg::Done) | Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if finished {
            self.finish(now);
        }
    }

    /// How often this path was present in completed open-handle polls.
    pub(super) fn observation(&self, path: &Path) -> (u32, u32) {
        self.observations
            .get(path)
            .copied()
            .unwrap_or((0, self.refreshes))
    }

    fn accept(&mut self, key: ProcessKey, listing: Listing, now: Instant) {
        if let Some((done, _)) = &mut self.progress {
            *done += 1;
        }
        if let Listing::Files { items, .. } = &listing {
            self.batch_paths.extend(
                items
                    .iter()
                    .filter(|file| file.kind == sweeploom_procio::OpenKind::File)
                    .map(|file| file.path.clone()),
            );
        }
        let kept = listing == Listing::Gone
            && self
                .cache
                .get(&key)
                .is_some_and(|old| matches!(old.listing, Listing::Files { .. }));
        if !kept {
            self.cache.insert(key, DiskEntry { listing, at: now });
        }
    }

    fn finish(&mut self, now: Instant) {
        self.refreshes = self.refreshes.saturating_add(1);
        for (path, (seen, total)) in &mut self.observations {
            *total = self.refreshes;
            if self.batch_paths.contains(path) {
                *seen = seen.saturating_add(1);
            }
        }
        for path in self.batch_paths.drain() {
            self.observations.entry(path).or_insert((1, self.refreshes));
        }
        for key in self.asked.drain(..) {
            self.cache.entry(key).or_insert_with(|| DiskEntry {
                listing: Listing::Unsupported("Open files could not be read."),
                at: now,
            });
        }
        self.rx = None;
        self.progress = None;
        self.next_due = Some(now + CADENCE);
    }

    /// Start a job when `keys` are shown and a read is due. At most one runs.
    pub(super) fn drive(
        &mut self,
        now: Instant,
        keys: &[ProcessKey],
        visible: bool,
        ctx: Option<&egui::Context>,
    ) {
        self.poll(now);
        if !visible || keys.is_empty() {
            return;
        }
        if self.store {
            for key in keys {
                self.cache.entry(*key).or_insert_with(|| DiskEntry {
                    listing: Listing::Unsupported(STORE_NOTE),
                    at: now,
                });
            }
            return;
        }
        if self.in_flight() {
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        if self.lacks(keys) || self.next_due.is_none_or(|due| now >= due) {
            self.spawn(keys);
        }
    }

    fn spawn(&mut self, keys: &[ProcessKey]) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let runner = Arc::clone(&self.runner);
        let work = keys.to_vec();
        let guard = tx.clone();
        let started = std::thread::Builder::new()
            .name("sweeploom-procio".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    runner(work, Limits::default(), tx)
                }));
                let _ = outcome;
                let _ = guard.send(DiskMsg::Done);
            });
        if started.is_err() {
            self.next_due = Some(Instant::now() + CADENCE);
            return;
        }
        #[cfg(test)]
        {
            self.spawns += 1;
        }
        self.progress = Some((0, keys.len()));
        self.asked = keys.to_vec();
        self.rx = Some(rx);
    }
}
