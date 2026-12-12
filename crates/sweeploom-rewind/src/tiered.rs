//! The encoded, tiered store (package R1). Until it lands, `TieredStore`
//! delegates to the reference `NaiveStore`, so the rest of the app is already
//! built against the final names.

use std::time::SystemTime;

use crate::frame::FrameIn;
use crate::naive::NaiveStore;
use crate::store::{Evicted, Store};
use crate::{Config, StoreKind, Tail};

/// The store `Config::new` picks. R1 flips this to `Tiered`.
pub const DEFAULT_STORE: StoreKind = StoreKind::Naive;

/// Delta-encoded chunks in two tiers.
#[derive(Default)]
pub struct TieredStore {
    inner: NaiveStore,
}

impl TieredStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Store for TieredStore {
    fn record(&mut self, frame: FrameIn) {
        self.inner.record(frame);
    }

    fn materialize(&self, at: SystemTime, open: Option<&FrameIn>) -> Option<(FrameIn, Tail)> {
        self.inner.materialize(at, open)
    }

    fn for_each_between(&self, from: SystemTime, to: SystemTime, f: &mut dyn FnMut(&FrameIn)) {
        self.inner.for_each_between(from, to, f);
    }

    fn evict(&mut self, newest: SystemTime, config: &Config) -> Evicted {
        self.inner.evict(newest, config)
    }

    fn bytes(&self) -> usize {
        self.inner.bytes()
    }

    fn times(&self) -> Vec<SystemTime> {
        self.inner.times()
    }

    fn oldest(&self) -> Option<SystemTime> {
        self.inner.oldest()
    }

    fn clear(&mut self) {
        self.inner.clear();
    }
}

/// A new empty store of `kind`.
#[must_use]
pub fn make(kind: StoreKind) -> Box<dyn Store> {
    match kind {
        StoreKind::Naive => Box::new(NaiveStore::new()),
        StoreKind::Tiered => Box::new(TieredStore::new()),
    }
}
