//! One cadence table for both recorders (frozen, Add-on M0, section 5.3).
//!
//! | Level | Set when | High | Balanced | Low |
//! |---|---|---|---|---|
//! | Live | a metric modal is open, or Disks › Activity is visible | 1 s | 1 s | 2 s |
//! | Visible | Overview (host) or Disks › Drives (disks) is visible | 1 s | 3 s | 8 s |
//! | Background | the window is shown elsewhere, or hidden with history kept | 60 s | 60 s | 120 s |
//! | Paused | hidden and "Keep history while hidden" is off | none | none | none |
//!
//! A level wanted by a view expires after two seconds unless the view renews it every frame, so a
//! closed view never keeps one-second sampling alive. Recorder threads sleep in [`Gate::wait`];
//! a change of level, [`Gate::stop`] or the end of the interval wakes them.
//!
//! Volumes read free space at their own pace: every 5 seconds while the window is visible, never
//! while it is hidden in the tray (the process of reading a network drive is not free).

#![allow(dead_code)] // The recorders (packages D4 and O) are the callers of wait, stop and waiters.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::prefs::PowerMode;

/// How long a wanted level lasts without being renewed.
pub const EXPIRY: Duration = Duration::from_secs(2);
/// A waiting thread looks again at least this often, so an expired level is noticed.
const RECHECK: Duration = Duration::from_millis(500);
/// Volume free space is read this often while the window is visible.
pub const VOLUMES_EVERY: Duration = Duration::from_secs(5);

/// Who is sampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// CPU, memory, network and GPU.
    Host,
    /// Disk counters.
    Disks,
    /// Volume free space.
    Volumes,
}

/// How closely a view wants to watch. Higher is faster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Slow history.
    Background,
    /// A chart or a tile is on screen.
    Visible,
    /// A modal or the Activity tab is open.
    Live,
}

#[derive(Default)]
struct State {
    hidden: bool,
    minimized: bool,
    background: bool,
    power: Option<PowerMode>,
    stopping: bool,
    waiters: usize,
    /// `wants[who][level]`: when the want was last renewed.
    wants: [[Option<Instant>; 3]; 3],
}

struct Inner {
    state: Mutex<State>,
    wake: Condvar,
}

/// Shared handle. Cloning shares the state.
#[derive(Clone)]
pub struct Gate {
    inner: Arc<Inner>,
}

const fn who_index(who: Who) -> usize {
    who as usize
}

const fn level_index(level: Level) -> usize {
    level as usize
}

/// The sampling interval of `who` at `level` and `power`. Volumes are handled separately.
#[must_use]
pub const fn table(level: Level, power: PowerMode) -> Duration {
    let secs = match (level, power) {
        (Level::Live, PowerMode::Low) => 2,
        (Level::Live, _) => 1,
        (Level::Visible, PowerMode::High) => 1,
        (Level::Visible, PowerMode::Balanced) => 3,
        (Level::Visible, PowerMode::Low) => 8,
        (Level::Background, PowerMode::Low) => 120,
        (Level::Background, _) => 60,
    };
    Duration::from_secs(secs)
}

impl Gate {
    /// A gate with the window visible, Balanced power and history kept while hidden.
    #[must_use]
    pub fn new() -> Self {
        let state = State {
            background: true,
            power: Some(PowerMode::Balanced),
            ..State::default()
        };
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                wake: Condvar::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The window is hidden in the tray (or shown again).
    pub fn set_hidden(&self, hidden: bool) {
        let mut state = self.lock();
        if state.hidden != hidden {
            state.hidden = hidden;
            self.inner.wake.notify_all();
        }
    }

    /// The window is minimized: nothing is on screen, so free space is not read.
    pub fn set_minimized(&self, minimized: bool) {
        let mut state = self.lock();
        if state.minimized != minimized {
            state.minimized = minimized;
            self.inner.wake.notify_all();
        }
    }

    /// "Keep history while hidden": hidden does not pause the recorders.
    pub fn set_background(&self, keep: bool) {
        let mut state = self.lock();
        if state.background != keep {
            state.background = keep;
            self.inner.wake.notify_all();
        }
    }

    /// The power mode of the app.
    pub fn set_power(&self, power: PowerMode) {
        let mut state = self.lock();
        if state.power != Some(power) {
            state.power = Some(power);
            self.inner.wake.notify_all();
        }
    }

    /// A view wants `who` at `level` from now. Call it every frame the view is on screen.
    pub fn want(&self, who: Who, level: Level) {
        self.want_at(who, level, Instant::now());
    }

    fn want_at(&self, who: Who, level: Level, now: Instant) {
        let mut state = self.lock();
        let before = Self::level_at(&state, who, now);
        state.wants[who_index(who)][level_index(level)] = Some(now);
        if Self::level_at(&state, who, now) != before {
            self.inner.wake.notify_all();
        }
    }

    /// The highest level wanted and not expired; none when no view wants anything.
    fn level_at(state: &State, who: Who, now: Instant) -> Option<Level> {
        [Level::Live, Level::Visible, Level::Background]
            .into_iter()
            .find(|level| {
                state.wants[who_index(who)][level_index(*level)]
                    .is_some_and(|at| now.saturating_duration_since(at) < EXPIRY)
            })
    }

    /// Seconds between samples for `who` now. `None` while paused.
    #[must_use]
    pub fn interval(&self, who: Who) -> Option<Duration> {
        self.interval_at(who, Instant::now())
    }

    fn interval_at(&self, who: Who, now: Instant) -> Option<Duration> {
        Self::interval_of(&self.lock(), who, now)
    }

    /// Block until it is time to sample `who` (true), or until [`stop`](Self::stop) or `cancel`
    /// says otherwise (false). The interval is read again every time the level changes.
    pub fn wait(&self, who: Who, cancel: &dyn Fn() -> bool) -> bool {
        let started = Instant::now();
        let mut state = self.lock();
        state.waiters += 1;
        let go = loop {
            if state.stopping || cancel() {
                break false;
            }
            let now = Instant::now();
            let due = Self::interval_of(&state, who, now)
                .is_some_and(|every| now.saturating_duration_since(started) >= every);
            if due {
                break true;
            }
            let (next, _) = self
                .inner
                .wake
                .wait_timeout(state, RECHECK)
                .unwrap_or_else(PoisonError::into_inner);
            state = next;
        };
        state.waiters -= 1;
        go
    }

    fn interval_of(state: &State, who: Who, now: Instant) -> Option<Duration> {
        let paused = state.hidden && !state.background;
        if paused && who != Who::Volumes {
            return None;
        }
        match who {
            Who::Volumes => (!state.hidden && !state.minimized).then_some(VOLUMES_EVERY),
            _ => Self::level_at(state, who, now)
                .or((!paused).then_some(Level::Background))
                .map(|level| table(level, state.power.unwrap_or(PowerMode::Balanced))),
        }
    }

    /// Wake every waiter and make every later `wait` return false.
    pub fn stop(&self) {
        self.lock().stopping = true;
        self.inner.wake.notify_all();
    }

    /// `stop` was called.
    #[must_use]
    pub fn stopping(&self) -> bool {
        self.lock().stopping
    }

    /// Threads waiting right now. Tests use it to see that drawing started no recorder.
    #[must_use]
    pub fn waiters(&self) -> usize {
        self.lock().waiters
    }
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "metrics_gate_tests.rs"]
mod tests;
