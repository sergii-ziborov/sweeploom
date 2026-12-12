//! Runs a call that may hang on a worker thread and gives up after a budget.
//!
//! UI Automation asks the browser for its tree. A browser that is busy or
//! frozen can take seconds to answer, so the caller never waits for it. At most
//! one such call runs at a time: while an abandoned one is still stuck, new
//! calls return at once instead of piling up threads.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

static BUSY: AtomicBool = AtomicBool::new(false);

/// Frees the busy flag when the worker ends, however it ends.
struct Release;

impl Drop for Release {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// Result of `work`, or `None` when it did not finish within `budget`, is
/// still running from an earlier call, or panicked.
pub(crate) fn run<T: Send + 'static>(
    budget: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("sweeploom-tabs".to_owned())
        .spawn(move || {
            let release = Release;
            let value = work();
            // Free the flag before the caller is woken, so a call that comes
            // right after this one finds it free.
            drop(release);
            let _ = tx.send(value);
        });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Release);
        return None;
    }
    rx.recv_timeout(budget).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One test at a time: the busy flag is process-wide.
    pub(crate) static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_finished_call_returns_its_value() {
        let _lock = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(run(Duration::from_secs(5), || 7), Some(7));
        assert_eq!(
            run(Duration::from_secs(5), || 8),
            Some(8),
            "flag is free again"
        );
    }

    #[test]
    fn a_stuck_call_times_out_and_blocks_the_next_one_until_it_ends() {
        let _lock = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (release, wait) = mpsc::channel::<()>();
        let stuck = run(Duration::from_millis(30), move || {
            let _ = wait.recv_timeout(Duration::from_secs(10));
            1
        });
        assert_eq!(stuck, None);
        assert_eq!(run(Duration::from_millis(30), || 2), None, "still busy");
        let _ = release.send(());
        let mut got = None;
        for _ in 0..200 {
            got = run(Duration::from_secs(1), || 3);
            if got.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(got, Some(3));
    }
}
