//! One worker thread per batch, watched by the calling thread.
//!
//! The worker reports after every item. When it stops reporting for
//! `STALL`, the caller runs the platform `cancel` hook; after `GRACE` more it
//! runs `release` (Windows closes the published duplicate), puts the item in
//! the process-wide skip-set, detaches the worker and returns partial lists
//! marked `timed_out`. From `MAX_ABANDONED` detached workers on, every batch
//! answers `Unsupported(PAUSED)`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::{Limits, Listing, OpenFile};

pub(crate) const STALL: Duration = Duration::from_millis(300);
pub(crate) const GRACE: Duration = Duration::from_millis(200);
pub(crate) const MAX_ABANDONED: usize = 3;
pub(crate) const PAUSED: &str =
    "Paused: handles stopped responding. Restart SweepLoom to try again.";

static ABANDONED: AtomicUsize = AtomicUsize::new(0);
static SKIP: Mutex<Option<HashSet<SkipKey>>> = Mutex::new(None);

/// `(pid, handle or fd)`.
pub(crate) type SkipKey = (u32, u64);

/// Test hook: the worker sleeps 1 s before this item.
#[cfg(test)]
pub(crate) static STALL_ON: Mutex<Option<SkipKey>> = Mutex::new(None);

/// State shared by the caller and its worker.
#[derive(Default)]
pub(crate) struct Shared {
    /// Raw handle the worker is querying right now; 0 when none. Whoever
    /// swaps it to 0 first owns closing it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) published: AtomicUsize,
    /// The caller gave up; the worker must stop at its next check.
    pub(crate) abandon: AtomicBool,
    current: AtomicUsize,
}

/// What one handle or fd turned out to be.
pub(crate) enum Outcome {
    File(OpenFile),
    NotFile,
    Failed,
}

/// Platform reactions to a stall.
pub(crate) struct Hooks {
    pub(crate) cancel: fn(&JoinHandle<()>),
    pub(crate) release: fn(&Shared),
}

/// No-op hooks for platforms without a cancellable handle.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) const NO_HOOKS: Hooks = Hooks {
    cancel: |_| {},
    release: |_| {},
};

enum Msg {
    Item(usize, Outcome),
    Member(usize),
}

pub(crate) fn paused() -> bool {
    ABANDONED.load(Ordering::SeqCst) >= MAX_ABANDONED
}

pub(crate) fn skipped(key: SkipKey) -> bool {
    SKIP.lock()
        .map(|guard| guard.as_ref().is_some_and(|set| set.contains(&key)))
        .unwrap_or(false)
}

fn remember_stall(key: SkipKey) {
    if let Ok(mut guard) = SKIP.lock() {
        guard.get_or_insert_with(HashSet::new).insert(key);
    }
}

/// Accumulated result for one member.
#[derive(Default)]
struct Partial {
    items: Vec<OpenFile>,
    index: HashMap<PathBuf, usize>,
    skipped: usize,
    truncated: bool,
}

impl Partial {
    fn add(&mut self, outcome: Outcome, max_items: usize) {
        let file = match outcome {
            Outcome::File(file) => file,
            Outcome::NotFile => return,
            Outcome::Failed => {
                self.skipped += 1;
                return;
            }
        };
        if let Some(&at) = self.index.get(&file.path) {
            let seen = &mut self.items[at];
            seen.read |= file.read;
            seen.write |= file.write;
            return;
        }
        if self.items.len() >= max_items {
            self.truncated = true;
            return;
        }
        self.index.insert(file.path.clone(), self.items.len());
        self.items.push(file);
    }

    fn finish(self, timed_out: bool) -> Listing {
        Listing::Files {
            items: self.items,
            truncated: self.truncated,
            timed_out,
            skipped: self.skipped,
        }
    }
}

/// Walk `groups` (items per member, each with its skip key) on one worker.
/// `emit(member, listing)` runs on the calling thread as members finish.
pub(crate) fn run<I, W>(
    groups: Vec<Vec<(SkipKey, I)>>,
    limits: &Limits,
    work: W,
    hooks: &Hooks,
    emit: &mut dyn FnMut(usize, Listing),
) where
    I: Send + 'static,
    W: FnMut(usize, I, &Shared) -> Outcome + Send + 'static,
{
    let started = Instant::now();
    let members = groups.len();
    let keys: Vec<SkipKey> = groups.iter().flatten().map(|(key, _)| *key).collect();
    let shared = Arc::new(Shared::default());
    let (tx, rx) = mpsc::channel();
    let Some(worker) = spawn(groups, work, Arc::clone(&shared), tx) else {
        for member in 0..members {
            emit(
                member,
                Listing::Unsupported("Could not start a worker thread."),
            );
        }
        return;
    };
    let mut partial: Vec<Partial> = (0..members).map(|_| Partial::default()).collect();
    let mut next = 0_usize;
    let mut last = Instant::now();
    let mut cancelled = false;
    let deadline = started + limits.budget;
    // Past the deadline: the item in flight gets its stall window, then is judged.
    let mut draining = false;
    loop {
        let now = Instant::now();
        let stall_at = last + if cancelled { STALL + GRACE } else { STALL };
        let wake = if draining {
            stall_at
        } else {
            stall_at.min(deadline)
        };
        let got = rx.recv_timeout(wake.saturating_duration_since(now));
        match got {
            Ok(Msg::Item(member, outcome)) => {
                last = Instant::now();
                cancelled = false;
                partial[member].add(outcome, limits.max_items);
            }
            Ok(Msg::Member(member)) => {
                cancelled = false;
                while next <= member {
                    let done = std::mem::take(&mut partial[next]);
                    emit(next, done.finish(false));
                    next += 1;
                }
                // After `emit`, so a slow sink never reads as a stalled worker.
                last = Instant::now();
                if next == members {
                    let _ = worker.join();
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                if now < stall_at {
                    // Deadline with the worker inside its stall window: it
                    // may be healthy, so wait for the item in flight.
                    shared.abandon.store(true, Ordering::SeqCst);
                    draining = true;
                    continue;
                }
                if !cancelled && (now < deadline || draining) {
                    (hooks.cancel)(&worker);
                    cancelled = true;
                    continue;
                }
                abandon(&shared, &keys, hooks);
                break;
            }
        }
        if draining {
            break;
        }
    }
    drop(worker);
    while next < members {
        let done = std::mem::take(&mut partial[next]);
        emit(next, done.finish(true));
        next += 1;
    }
}

/// The worker is stuck on one item: release it, remember it, detach the worker.
fn abandon(shared: &Shared, keys: &[SkipKey], hooks: &Hooks) {
    shared.abandon.store(true, Ordering::SeqCst);
    (hooks.release)(shared);
    if let Some(key) = keys.get(shared.current.load(Ordering::SeqCst)) {
        remember_stall(*key);
    }
    ABANDONED.fetch_add(1, Ordering::SeqCst);
}

fn spawn<I, W>(
    groups: Vec<Vec<(SkipKey, I)>>,
    mut work: W,
    shared: Arc<Shared>,
    tx: mpsc::Sender<Msg>,
) -> Option<JoinHandle<()>>
where
    I: Send + 'static,
    W: FnMut(usize, I, &Shared) -> Outcome + Send + 'static,
{
    let body = move || {
        let mut index = 0_usize;
        for (member, items) in groups.into_iter().enumerate() {
            for (_key, item) in items {
                if shared.abandon.load(Ordering::SeqCst) {
                    return;
                }
                shared.current.store(index, Ordering::SeqCst);
                index += 1;
                // Windows calls the hook itself, while its duplicate is published.
                #[cfg(all(test, not(windows)))]
                stall_hook(_key);
                let outcome = work(member, item, &shared);
                if tx.send(Msg::Item(member, outcome)).is_err() {
                    return;
                }
            }
            if tx.send(Msg::Member(member)).is_err() {
                return;
            }
        }
    };
    std::thread::Builder::new()
        .name("sweeploom-procio-h".into())
        .spawn(body)
        .ok()
}

/// Test hook: sleep 1 s when `key` is the armed item.
#[cfg(test)]
pub(crate) fn stall_hook(key: SkipKey) {
    let hit = STALL_ON
        .lock()
        .map(|guard| *guard == Some(key))
        .unwrap_or(false);
    if hit {
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
