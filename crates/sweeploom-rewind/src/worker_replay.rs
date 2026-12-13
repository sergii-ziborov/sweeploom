//! Reusing replay work, and thinning when recording falls behind.
//!
//! A replay rebuilds the network state of the 300 s before a moment. Two
//! things save most of that work while the user scrubs:
//!
//! - **Continuing.** After a moment at T, a later moment T2 steps only the
//!   frames in `(T, T2]` into the same replay.
//! - **Checkpoints.** Copies of the replay state at chunk starts, in an LRU
//!   bounded by bytes. A step back restarts from the newest one before it.
//!
//! A saved state covers every frame from its `origin` on, so it is used only
//! when its origin is no later than the new span's start: the result is the
//! same as a fresh replay's. Everything is dropped when a new rewound session
//! starts (a request that does not follow the last one), after two idle
//! minutes, and on clear.

use std::any::Any;
use std::time::{Duration, Instant, SystemTime};

use crate::NetReplay;

/// Saved states go after this long without a request.
pub(crate) const IDLE: Duration = Duration::from_secs(120);

struct Saved {
    at: SystemTime,
    origin: SystemTime,
    state: Box<dyn Any + Send>,
    bytes: usize,
    used: u64,
}

/// The continuation point and the checkpoints.
#[derive(Default)]
pub(crate) struct Reuse {
    /// The replay holds every frame of `origin..=at`.
    cursor: Option<(SystemTime, SystemTime)>,
    saved: Vec<Saved>,
    last_seq: Option<u64>,
    clock: u64,
    asked: Option<Instant>,
}

impl Reuse {
    /// A materialize request arrived. One that does not directly follow the
    /// previous request belongs to a new rewound session.
    pub(crate) fn ask(&mut self, seq: u64) {
        if self.last_seq.is_none_or(|last| seq != last.wrapping_add(1)) {
            self.drop_all();
        }
        self.last_seq = Some(seq);
        self.asked = Some(Instant::now());
    }

    /// Forget the continuation point and every checkpoint.
    pub(crate) fn drop_all(&mut self) {
        self.cursor = None;
        self.saved = Vec::new();
    }

    /// Drop everything after [`IDLE`] without a request. True when it did.
    pub(crate) fn idle(&mut self) -> bool {
        let held = self.cursor.is_some() || !self.saved.is_empty();
        if held && self.asked.is_some_and(|asked| asked.elapsed() > IDLE) {
            self.drop_all();
            self.asked = None;
            return true;
        }
        false
    }

    /// Bytes of the checkpoints.
    pub(crate) fn bytes(&self) -> usize {
        self.saved.iter().map(|saved| saved.bytes).sum()
    }

    /// Checkpoints held.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.saved.len()
    }

    /// Set `replay` up for a moment at `target` whose span starts at `from`.
    /// Returns the time after which frames still need stepping (`None`: it
    /// started fresh and every frame from `from` on is needed) and the origin
    /// of the state.
    pub(crate) fn begin<R: NetReplay>(
        &mut self,
        replay: &mut R,
        target: SystemTime,
        from: SystemTime,
    ) -> (Option<SystemTime>, SystemTime) {
        if let Some((at, origin)) = self.cursor
            && at <= target
            && at >= from
            && origin <= from
        {
            return (Some(at), origin);
        }
        self.clock += 1;
        let best = (self.saved.iter_mut())
            .filter(|s| s.origin <= from && s.at >= from && s.at <= target)
            .max_by_key(|s| s.at);
        if let Some(best) = best
            && replay.restore(best.state.as_ref())
        {
            best.used = self.clock;
            return (Some(best.at), best.origin);
        }
        replay.start();
        (None, from)
    }

    /// The replay now holds every frame of `origin..=at`.
    pub(crate) fn reached(&mut self, at: SystemTime, origin: SystemTime) {
        self.cursor = Some((at, origin));
    }

    /// Save the replay state at frame `at`, if it fits in `budget` bytes.
    pub(crate) fn save<R: NetReplay>(&mut self, replay: &R, at: SystemTime, origin: SystemTime, budget: usize) {
        if replay.bytes() > budget || self.saved.iter().any(|s| s.at == at && s.origin <= origin) {
            return;
        }
        let Some((state, bytes)) = replay.checkpoint() else {
            return;
        };
        if bytes > budget {
            return;
        }
        while self.bytes() + bytes > budget {
            let Some(oldest) = (0..self.saved.len()).min_by_key(|&i| self.saved[i].used) else {
                break;
            };
            self.saved.swap_remove(oldest);
        }
        self.clock += 1;
        self.saved.push(Saved {
            at,
            origin,
            state,
            bytes,
            used: self.clock,
        });
    }
}

/// Recording every other sample when three in a row took too long.
#[derive(Default)]
pub(crate) struct Thin {
    slow: u32,
    fast: u32,
    flip: bool,
    /// Every other sample is skipped.
    pub on: bool,
}

/// A recording slower than this counts as falling behind.
fn limit() -> Duration {
    if cfg!(debug_assertions) {
        Duration::from_millis(500)
    } else {
        Duration::from_millis(50)
    }
}

impl Thin {
    /// True when this sample is to be skipped.
    pub(crate) fn skip(&mut self) -> bool {
        if !self.on {
            return false;
        }
        self.flip = !self.flip;
        self.flip
    }

    /// A recording took `spent`. Three slow ones in a row turn thinning on;
    /// thirty quick ones turn it off again.
    pub(crate) fn took(&mut self, spent: Duration) {
        if spent > limit() {
            self.slow += 1;
            self.fast = 0;
            self.on |= self.slow >= 3;
        } else {
            self.slow = 0;
            self.fast += 1;
            if self.fast >= 30 {
                self.on = false;
            }
        }
    }
}
