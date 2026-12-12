//! What the UI reads without asking the worker.

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::lifetimes::Lifetimes;
use crate::{Event, Presence, SparkPoint, Stats, Subject};

/// Published state. The worker holds the lock only to swap pointers; the UI
/// uses `try_lock` and reuses last frame's copy when it is busy.
pub struct Shared {
    /// One point per recorded frame, in chunks of 64.
    pub spark: Vec<Arc<[SparkPoint]>>,
    /// Events, in chunks of 128.
    pub events: Vec<Arc<[Event]>>,
    /// Oldest frame kept.
    pub oldest: Option<SystemTime>,
    /// Newest frame recorded.
    pub newest: Option<SystemTime>,
    /// Frames from here on are kept as sampled, older ones merged.
    pub fast_from: Option<SystemTime>,
    /// Set when the memory cap dropped frames: the oldest frame kept.
    pub cut_by_cap: Option<SystemTime>,
    /// Counters.
    pub stats: Stats,
    /// Set after an internal error. No process data in the text.
    pub error: Option<String>,
    /// Bumps whenever anything above changed.
    pub generation: u64,
    pub(crate) lives: Arc<Mutex<Lifetimes>>,
}

impl Shared {
    pub(crate) fn new(lives: Arc<Mutex<Lifetimes>>) -> Self {
        Self {
            spark: Vec::new(),
            events: Vec::new(),
            oldest: None,
            newest: None,
            fast_from: None,
            cut_by_cap: None,
            stats: Stats::default(),
            error: None,
            generation: 0,
            lives,
        }
    }

    /// Whether `subject` existed at `at`. `Unknown` when the lifetimes are busy.
    #[must_use]
    pub fn presence(&self, subject: &Subject, at: SystemTime) -> Presence {
        self.lives
            .try_lock()
            .map_or(Presence::Unknown, |lives| lives.presence(subject, at))
    }

    /// First and last sighting of `subject`, when the lifetimes are free.
    #[must_use]
    pub fn span(&self, subject: &Subject) -> Option<(SystemTime, SystemTime)> {
        self.lives.try_lock().ok()?.span(subject)
    }

    /// Name of `subject` as first seen.
    #[must_use]
    pub fn label(&self, subject: &Subject) -> Option<Arc<str>> {
        self.lives.try_lock().ok()?.label(subject)
    }
}
