//! Settings, control messages and counters.

use std::any::Any;
use std::time::{Duration, SystemTime};

use crate::{CHECKPOINT_BYTES, FAST_SPAN, SLOW_STEP};

/// Which store holds the frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreKind {
    /// Whole frames in a deque. The reference model.
    Naive,
    /// Delta-encoded chunks.
    Tiered,
}

/// Window, cap and tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// How far back the timeline reaches.
    pub window: Duration,
    /// Hard cap on the store's bytes.
    pub cap_bytes: usize,
    /// Frames this young are kept as sampled.
    pub fast_span: Duration,
    /// Older frames are merged to one per step.
    pub slow_step: Duration,
    /// Bytes of replay checkpoints kept while rewound.
    pub checkpoint_bytes: usize,
    /// Which store.
    pub store: StoreKind,
}

impl Config {
    /// A config for a window in seconds and a cap in MiB.
    #[must_use]
    pub fn new(window_secs: u64, cap_mib: usize) -> Self {
        Self {
            window: Duration::from_secs(window_secs),
            cap_bytes: cap_mib << 20,
            fast_span: FAST_SPAN,
            slow_step: SLOW_STEP,
            checkpoint_bytes: CHECKPOINT_BYTES,
            store: crate::tiered::DEFAULT_STORE,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new(600, 32)
    }
}

/// Why the timeline was cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearReason {
    /// The window went to the tray (only with In the tray = Clear).
    Hidden,
    /// The OS locked.
    OsLock,
    /// The machine slept.
    Sleep,
    /// The user turned the timeline off.
    Off,
    /// The user pressed Clear.
    User,
    /// The worker failed.
    Error,
}

impl ClearReason {
    /// Text for the Cleared marker.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hidden => "Timeline cleared: hidden to the tray",
            Self::OsLock => "Timeline cleared: the OS locked",
            Self::Sleep => "Timeline cleared: the machine slept",
            Self::Off => "Timeline turned off",
            Self::User => "Timeline cleared",
            Self::Error => "Timeline reset after an error",
        }
    }
}

/// Which frame a materialize request lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    /// The newest frame at or before the time (the oldest if there is none).
    AtOrBefore,
    /// The newest frame strictly before the time.
    Before,
    /// The first frame strictly after the time (the newest if there is none).
    After,
}

/// Messages to the worker that are not samples or notes.
pub enum Control {
    /// New window or cap.
    Configure(Config),
    /// Build the moment at `at`. Only the newest request runs.
    Materialize {
        /// Request id; the answer carries it.
        seq: u64,
        /// Wanted time.
        at: SystemTime,
        /// Snapping rule.
        snap: Snap,
    },
    /// Drop everything.
    Clear(ClearReason),
    /// The window went to the tray (`hidden`) or came back.
    Tray {
        /// When.
        at: SystemTime,
        /// True when hidden.
        hidden: bool,
    },
    /// A value for the worker to free, so the UI thread never does.
    Trash(Box<dyn Any + Send>),
    /// Start recording again after an internal error.
    Restart,
    /// Stop the thread.
    Stop,
    /// Test hook: panic inside the worker.
    #[cfg(any(test, debug_assertions))]
    Panic,
}

/// Counters the Settings pane and the bar read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Bytes of the store (frames, events, lifetimes, spark).
    pub bytes: usize,
    /// Bytes that exist only while rewound or in flight.
    pub transient_bytes: usize,
    /// Frames held.
    pub frames: usize,
    /// Keyframes held (encoded store only).
    pub keyframes: usize,
    /// Samples the tap dropped because the queue was full.
    pub dropped: u64,
    /// Notes that arrived after their frame was sealed.
    pub late_notes: u64,
    /// The worker records every other sample to keep up.
    pub thinned: bool,
    /// 95th percentile of the last recordings, microseconds.
    pub record_us_p95: u32,
    /// How long the last seek took, milliseconds.
    pub seek_ms_last: u32,
}
