//! A PDH query with English counter names. Owner: O. Stub.

/// A set of counters read together. Wildcard counters are read with
/// `PdhGetFormattedCounterArrayW`; a rate needs two collections.
#[derive(Debug, Default)]
pub struct Query {
    collected: u32,
}

impl Query {
    /// An empty query.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many times `collect` ran.
    #[must_use]
    pub fn collections(&self) -> u32 {
        self.collected
    }

    /// Collect the counters now. Stub: only counts.
    pub fn collect(&mut self) {
        self.collected += 1;
    }
}
