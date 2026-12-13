//! What a frame store must do. `NaiveStore` is the reference model; the
//! encoded `TieredStore` must match it.

use std::time::SystemTime;

use crate::frame::FrameIn;
use crate::{Config, Tail};

/// What one eviction pass dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// Frames dropped (any reason).
    pub frames: usize,
    /// Set when the memory cap, not the window, dropped frames: the oldest
    /// frame still kept.
    pub cut_by_cap: Option<SystemTime>,
}

/// Sealed frames, oldest first. The newest frame stays open outside the
/// store until the next sample arrives (`open` below).
pub trait Store: Send {
    /// Append a sealed frame.
    fn record(&mut self, frame: FrameIn);

    /// The newest frame at or before `at` (the oldest when `at` is older than
    /// all) with the 60-frame tail ending at it. `open` is the unsealed newest
    /// frame and takes part as the last frame.
    fn materialize(&self, at: SystemTime, open: Option<&FrameIn>) -> Option<(FrameIn, Tail)>;

    /// Visit sealed frames with `from <= at <= to`, oldest first.
    fn for_each_between(&self, from: SystemTime, to: SystemTime, f: &mut dyn FnMut(&FrameIn));

    /// Apply the window and the memory cap, with `newest` as "now".
    fn evict(&mut self, newest: SystemTime, config: &Config) -> Evicted;

    /// Estimated heap bytes of the sealed frames.
    fn bytes(&self) -> usize;

    /// Times of the sealed frames, oldest first.
    fn times(&self) -> Vec<SystemTime>;

    /// Time of the oldest sealed frame.
    fn oldest(&self) -> Option<SystemTime>;

    /// Drop everything and release the memory.
    fn clear(&mut self);
}
