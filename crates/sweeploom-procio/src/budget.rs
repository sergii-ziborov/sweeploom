//! Abandoned-worker budgets and batch serialization.
//!
//! A worker that stops answering is detached and leaks. Foreground batches
//! (the Inspector) and background batches (Watch) count their abandons apart,
//! so a Watch stall can never pause the Inspector's Disk tab. Foreground pauses
//! after three abandons; background stops after one, so at most one Watch
//! worker leaks per session. Every batch holds one process-wide lock, so a
//! Watch batch and an Inspector batch never walk handles at the same time.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Foreground abandons before every foreground listing pauses.
pub(crate) const MAX_FOREGROUND: usize = 3;
/// Background abandons before every background listing stops.
pub(crate) const MAX_BACKGROUND: usize = 1;

/// Foreground answer once paused.
pub(crate) const PAUSED: &str =
    "Paused: handles stopped responding. Restart SweepLoom to try again.";
/// Background answer once stopped.
pub(crate) const STOPPED: &str =
    "File checks stopped: a process did not answer; restart SweepLoom to retry";

static FOREGROUND: AtomicUsize = AtomicUsize::new(0);
static BACKGROUND: AtomicUsize = AtomicUsize::new(0);
static BATCH: Mutex<()> = Mutex::new(());

/// True once foreground listings are paused for the session.
pub(crate) fn paused() -> bool {
    FOREGROUND.load(Ordering::SeqCst) >= MAX_FOREGROUND
}

/// True once background listings are stopped for the session.
pub(crate) fn background_stopped() -> bool {
    BACKGROUND.load(Ordering::SeqCst) >= MAX_BACKGROUND
}

/// The `Unsupported` text for a batch that must not run, if any.
pub(crate) fn blocked(background: bool) -> Option<&'static str> {
    if background {
        background_stopped().then_some(STOPPED)
    } else {
        paused().then_some(PAUSED)
    }
}

/// Count one detached worker against its own budget.
pub(crate) fn record_abandon(background: bool) {
    let counter = if background { &BACKGROUND } else { &FOREGROUND };
    counter.fetch_add(1, Ordering::SeqCst);
}

/// Hold for a whole batch. A panicked batch does not poison later ones.
pub(crate) fn serialize() -> MutexGuard<'static, ()> {
    BATCH.lock().unwrap_or_else(PoisonError::into_inner)
}
