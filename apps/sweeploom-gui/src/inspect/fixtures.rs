//! Deterministic data for tests and the shot tour: processes, listings, I/O.
//! Built only for tests and debug builds.

use std::time::{Duration, Instant};

use sweeploom_core::ProcessKey;
use sweeploom_procio::IoTotals;

use super::io_track::IoTrack;

#[cfg(test)]
mod builders;
#[cfg(test)]
pub(super) use builders::{listing, process, session};

/// Cumulative totals as the OS would report them.
pub(super) fn totals(read: u64, write: u64) -> IoTotals {
    IoTotals {
        read_bytes: read,
        write_bytes: write,
        other_bytes: None,
        logical: None,
        history_ok: false,
    }
}

/// Two probes four seconds apart, so the tiles show rates.
pub(super) fn seed_io(io: &mut IoTrack, key: ProcessKey, now: Instant) {
    let earlier = now.checked_sub(Duration::from_secs(4)).unwrap_or(now);
    io.inject(vec![(key, Ok(totals(2_400_000_000, 812_000_000)))], earlier);
    io.inject(vec![(key, Ok(totals(2_456_000_000, 824_400_000)))], now);
}
