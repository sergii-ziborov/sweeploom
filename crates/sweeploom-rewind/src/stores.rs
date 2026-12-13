//! The two stores behind one type, so the worker can use each one's walk and
//! counters without a trait change.

use std::time::SystemTime;

use crate::frame::FrameIn;
use crate::naive::NaiveStore;
use crate::store::{Evicted, Store};
use crate::tiered::TieredStore;
use crate::walk::{Visit, visit_frame};
use crate::{Config, StoreKind, Tail};

/// Either store.
pub(crate) enum Stores {
    Naive(NaiveStore),
    Tiered(Box<TieredStore>),
}

/// A new empty store of `kind`.
pub(crate) fn make(kind: StoreKind) -> Stores {
    match kind {
        StoreKind::Naive => Stores::Naive(NaiveStore::new()),
        StoreKind::Tiered => Stores::Tiered(Box::default()),
    }
}

impl Stores {
    fn inner(&self) -> &dyn Store {
        match self {
            Self::Naive(store) => store,
            Self::Tiered(store) => &**store,
        }
    }

    fn inner_mut(&mut self) -> &mut dyn Store {
        match self {
            Self::Naive(store) => store,
            Self::Tiered(store) => &mut **store,
        }
    }

    /// The light walk over the frames with `from <= at <= to`, oldest first.
    pub(crate) fn walk(&self, from: SystemTime, to: SystemTime, visit: &mut Visit<'_>) {
        match self {
            Self::Naive(store) => {
                let mut n = 0;
                store.for_each_between(from, to, &mut |frame| {
                    visit_frame(frame, n, visit);
                    n += 1;
                });
            }
            Self::Tiered(store) => store.walk(from, to, visit),
        }
    }

    /// Keyframes held (0 for the naive store).
    pub(crate) fn keyframes(&self) -> usize {
        match self {
            Self::Naive(_) => 0,
            Self::Tiered(store) => store.keyframes(),
        }
    }
}

impl Store for Stores {
    fn record(&mut self, frame: FrameIn) {
        self.inner_mut().record(frame);
    }

    fn materialize(&self, at: SystemTime, open: Option<&FrameIn>) -> Option<(FrameIn, Tail)> {
        self.inner().materialize(at, open)
    }

    fn for_each_between(&self, from: SystemTime, to: SystemTime, f: &mut dyn FnMut(&FrameIn)) {
        self.inner().for_each_between(from, to, f);
    }

    fn evict(&mut self, newest: SystemTime, config: &Config) -> Evicted {
        self.inner_mut().evict(newest, config)
    }

    fn bytes(&self) -> usize {
        self.inner().bytes()
    }

    fn times(&self) -> Vec<SystemTime> {
        self.inner().times()
    }

    fn oldest(&self) -> Option<SystemTime> {
        self.inner().oldest()
    }

    fn clear(&mut self) {
        self.inner_mut().clear();
    }
}
