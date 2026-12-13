//! The rewind timeline: a short, in-memory history of everything the live
//! views draw, so the user can stop and look back.
//!
//! One worker thread owns the frames. The UI offers samples through a
//! non-blocking [`Tap`], sends small notes, asks for past moments and reads
//! [`Shared`]. Nothing here touches the disk or logs frame contents.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), warn(missing_docs))]

mod codec;
mod codec_flow;
mod codec_proc;
mod config;
mod convert;
mod dict;
mod event;
mod events;
mod fake;
mod fake_story;
mod fake_world;
mod frame;
mod handle;
mod legacy;
mod lifetimes;
mod merge;
mod naive;
mod publish;
mod shared;
mod slots;
mod store;
mod stores;
mod tiered;
mod tiered_read;
mod tiers;
mod types;
mod varint;
mod walk;
mod worker;
mod worker_loop;
mod worker_moment;
mod worker_replay;

#[cfg(test)]
mod tests_naive;
#[cfg(test)]
mod tests_equiv;
#[cfg(test)]
mod tests_evict;
#[cfg(test)]
mod tests_privacy;
#[cfg(test)]
mod tests_worker;
#[cfg(test)]
mod tests_worker_more;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use config::{ClearReason, Config, Control, Snap, Stats, StoreKind};
pub use event::{Event, EventKind, Presence, Subject};
pub use events::EventLog;
pub use fake::{FakeShape, FakeTimeline};
pub use frame::{FrameIn, LastScores, Shape, sessions_of, to_moment};
pub use handle::{Handle, Tap};
pub use lifetimes::Lifetimes;
pub use naive::NaiveStore;
pub use publish::{ChunkBuf, Timed};
pub use shared::Shared;
pub use store::{Evicted, Store};
pub use tiered::TieredStore;
pub use types::{
    AlertNote, FlowId, FlowStamp, HostAt, HostNote, Level, Moment, NetReplay, NetSource, Note,
    ProcTail, RecordKind, Sample, ScoreNote, SessionScore, Tail,
};

/// Frames this young are kept as sampled.
pub const FAST_SPAN: Duration = Duration::from_secs(120);
/// Older frames are merged to one per step.
pub const SLOW_STEP: Duration = Duration::from_secs(5);
/// Two samples closer than this replace each other.
pub const MIN_STEP: Duration = Duration::from_secs(1);
/// Frames per fast chunk.
pub const KEY_FAST: usize = 30;
/// Frames per slow chunk.
pub const KEY_SLOW: usize = 12;
/// Most events kept.
pub const EVENT_CAP: usize = 8192;
/// Shortest gap that counts as "Not recorded".
pub const GAP_MIN: Duration = Duration::from_secs(30);
/// A stall between UI frames (or hidden samples) longer than this means the machine slept.
pub const STALL_CLEAR: Duration = Duration::from_secs(120);
/// How far before a moment the flow replay starts.
pub const REPLAY_SPAN: Duration = Duration::from_secs(300);
/// Bytes of replay checkpoints kept while rewound.
pub const CHECKPOINT_BYTES: usize = 4 << 20;
/// Points in a process's CPU spark.
pub const TAIL_SPARK: usize = 40;

/// One bar column's worth of data, for every frame, never merged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SparkPoint {
    /// Unix milliseconds.
    pub at_ms: u64,
    /// Network bytes per second, receive plus transmit.
    pub net_bps: f32,
    /// Whole-machine CPU percent, 0 to 100.
    pub cpu: u8,
    /// Memory in use, percent of total.
    pub mem: u8,
    /// Bit 0: light sample. Bit 1: taken while hidden in the tray.
    pub flags: u8,
}

impl Timed for SparkPoint {
    fn at_ms(&self) -> u64 {
        self.at_ms
    }
}

/// Unix milliseconds of `time`; 0 before the epoch.
#[must_use]
pub fn unix_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
