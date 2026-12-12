//! The two lockers. `RealLocker` and its only call exist outside test builds; the runtime gates
//! decide whether a normal run may use it at all.
//!
//! Compile-time gates: `sweeploom-devices` has the call only with `real-lock` and never in its
//! own tests; here `RealLocker` is `cfg(not(test))`, so no GUI unit test can name it.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Something that can lock this PC (or pretend to).
pub(crate) trait Locker: Send + Sync {
    /// Lock now.
    fn lock(&self) -> io::Result<()>;

    /// True when `lock` really locks Windows.
    fn real(&self) -> bool {
        false
    }
}

/// Records that a lock was asked for. Never locks.
#[derive(Default)]
pub(crate) struct NoticeLocker {
    calls: AtomicUsize,
}

impl NoticeLocker {
    /// How many times a lock was asked for.
    pub(crate) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Locker for NoticeLocker {
    fn lock(&self) -> io::Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// The three environment facts that keep a run from locking the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gates {
    /// `SWEEPLOOM_SHOTS` is set (a screenshot run).
    pub shots: bool,
    /// A `SWEEPLOOM_SHOTS_FAKE` token is set.
    pub shots_fake: bool,
    /// `SWEEPLOOM_NO_LOCK` is set (agents and CI set it whenever they run the binary).
    pub no_lock: bool,
}

impl Gates {
    /// Read the process environment.
    pub(crate) fn from_env() -> Self {
        let set = |name| std::env::var_os(name).is_some();
        Self {
            shots: set("SWEEPLOOM_SHOTS"),
            shots_fake: set("SWEEPLOOM_SHOTS_FAKE"),
            no_lock: set("SWEEPLOOM_NO_LOCK"),
        }
    }

    /// True when nothing forbids a real lock.
    pub(crate) fn open(self) -> bool {
        !self.shots && !self.shots_fake && !self.no_lock
    }
}

/// Locks Windows through `sweeploom_devices`.
#[cfg(not(test))]
pub(crate) struct RealLocker;

#[cfg(not(test))]
impl Locker for RealLocker {
    fn lock(&self) -> io::Result<()> {
        sweeploom_devices::lock_workstation()
    }

    fn real(&self) -> bool {
        true
    }
}

/// The locker of a normal run: real only when every runtime gate is open.
#[cfg(not(test))]
pub(crate) fn runtime_locker() -> Box<dyn Locker> {
    if Gates::from_env().open() {
        Box::new(RealLocker)
    } else {
        Box::new(NoticeLocker::default())
    }
}

/// The locker of a test build: never real.
#[cfg(test)]
pub(crate) fn runtime_locker() -> Box<dyn Locker> {
    Box::new(NoticeLocker::default())
}
