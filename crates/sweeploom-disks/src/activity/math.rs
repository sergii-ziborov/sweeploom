//! Rates from counters, and the history records for disks and volumes. Pure. Frozen (M0).
//!
//! Counters only grow; anything that went down is a reset (reboot, re-plug) and the interval is
//! dropped. The 32-bit request counts of Windows wrap, so their deltas use `wrapping_sub`.

use sweeploom_history::ringfile::Record;
use sweeploom_history::tiered::Fold;

use super::{Counters, DiskPoint, FLAG_SPREAD, NO_TEMP, Rates, VolumePoint};

const TICKS_PER_S: f64 = 10_000_000.0;
const TICKS_PER_MS: f64 = 10_000.0;

/// Delta of a request counter. A drop inside the `u32` range is a wrap of the Windows counter.
fn count_delta(prev: u64, next: u64) -> Option<u64> {
    if next >= prev {
        Some(next - prev)
    } else if prev <= u64::from(u32::MAX) {
        Some(u64::from((next as u32).wrapping_sub(prev as u32)))
    } else {
        None
    }
}

fn delta(prev: Option<u64>, next: Option<u64>) -> Option<u64> {
    next?.checked_sub(prev?)
}

/// What changed between two reads. `None` when the clock did not advance or a byte counter went
/// down (a reset): that interval is dropped and the caller records a gap.
#[must_use]
pub fn rates(prev: &Counters, next: &Counters) -> Option<Rates> {
    let dt = next
        .clock_100ns
        .checked_sub(prev.clock_100ns)
        .filter(|dt| *dt > 0)? as f64;
    let read_bytes = next.read_bytes.checked_sub(prev.read_bytes)?;
    let write_bytes = next.write_bytes.checked_sub(prev.write_bytes)?;
    let reads = count_delta(prev.reads, next.reads)?;
    let writes = count_delta(prev.writes, next.writes)?;
    let secs = dt / TICKS_PER_S;
    let read_time = delta(prev.read_time_100ns, next.read_time_100ns);
    let write_time = delta(prev.write_time_100ns, next.write_time_100ns);
    let busy = match (
        delta(prev.idle_100ns, next.idle_100ns),
        delta(prev.busy_ms, next.busy_ms),
    ) {
        (Some(idle), _) => Some(100.0 * (1.0 - idle as f64 / dt)),
        (None, Some(ms)) => Some(100.0 * ms as f64 / (dt / TICKS_PER_MS)),
        _ => None,
    };
    let queue = match (
        read_time.zip(write_time),
        delta(prev.weighted_ms, next.weighted_ms),
    ) {
        (Some((r, w)), _) => Some((r + w) as f64 / dt),
        (None, Some(ms)) => Some(ms as f64 / (dt / TICKS_PER_MS)),
        _ => None,
    };
    let per_request = |time: Option<u64>, count: u64| {
        time.filter(|_| count > 0)
            .map(|t| (t as f64 / count as f64 / TICKS_PER_MS) as f32)
    };
    Some(Rates {
        secs: secs as f32,
        read_bps: read_bytes as f64 / secs,
        write_bps: write_bytes as f64 / secs,
        reads_ps: (reads as f64 / secs) as f32,
        writes_ps: (writes as f64 / secs) as f32,
        busy_pct: busy.map(|b| b.clamp(0.0, 100.0) as f32),
        read_ms: per_request(read_time, reads),
        write_ms: per_request(write_time, writes),
        queue: queue.map(|q| q.max(0.0) as f32),
        in_flight: next.in_flight,
    })
}

/// A live point from rates: bytes and requests are totals over the interval that ended at `at`.
#[must_use]
pub fn point_from(rates: &Rates, at: u32, temp_c: Option<i16>) -> DiskPoint {
    let secs = f64::from(rates.secs);
    let requests = (f64::from(rates.reads_ps) + f64::from(rates.writes_ps)) * secs;
    let (reads, writes) = (f64::from(rates.reads_ps), f64::from(rates.writes_ps));
    let resp_ms = match (rates.read_ms, rates.write_ms) {
        (Some(r), Some(w)) if reads + writes > 0.0 => {
            (f64::from(r) * reads + f64::from(w) * writes) / (reads + writes)
        }
        (Some(r), _) if reads > 0.0 => f64::from(r),
        (_, Some(w)) if writes > 0.0 => f64::from(w),
        _ => 0.0,
    };
    let busy = rates.busy_pct.map_or(0.0, |b| f64::from(b) * 10.0);
    DiskPoint {
        at,
        secs: rates.secs.round().clamp(1.0, f32::from(u16::MAX)) as u16,
        flags: 0,
        temp_c: temp_c.map_or(NO_TEMP, |t| t.clamp(-127, 127) as i8),
        read: (rates.read_bps * secs).round() as u64,
        write: (rates.write_bps * secs).round() as u64,
        busy_permille: busy.round() as u16,
        busy_max_permille: busy.round() as u16,
        resp_us: (resp_ms * 1000.0) as u32,
        requests: requests.round() as u32,
        queue_x100: (rates.queue.map_or(0.0, f32::from) * 100.0)
            .round()
            .min(65_535.0) as u16,
    }
}

fn weighted(a: u64, wa: u64, b: u64, wb: u64) -> u64 {
    (a * wa + b * wb + (wa + wb) / 2)
        .checked_div(wa + wb)
        .unwrap_or(0)
}

impl Record for DiskPoint {
    const SIZE: usize = 40;
    const KIND: u16 = 2;

    fn at(&self) -> u32 {
        self.at
    }

    fn write(&self, out: &mut [u8]) {
        out[..4].copy_from_slice(&self.at.to_le_bytes());
        out[4..6].copy_from_slice(&self.secs.to_le_bytes());
        out[6] = self.flags;
        out[7] = self.temp_c as u8;
        out[8..16].copy_from_slice(&self.read.to_le_bytes());
        out[16..24].copy_from_slice(&self.write.to_le_bytes());
        out[24..26].copy_from_slice(&self.busy_permille.to_le_bytes());
        out[26..28].copy_from_slice(&self.busy_max_permille.to_le_bytes());
        out[28..32].copy_from_slice(&self.resp_us.to_le_bytes());
        out[32..36].copy_from_slice(&self.requests.to_le_bytes());
        out[36..38].copy_from_slice(&self.queue_x100.to_le_bytes());
        out[38..40].fill(0);
    }

    fn read(bytes: &[u8]) -> Self {
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]));
        Self {
            at: u32_at(0),
            secs: u16_at(4),
            flags: bytes[6],
            temp_c: bytes[7] as i8,
            read: u64_at(8),
            write: u64_at(16),
            busy_permille: u16_at(24),
            busy_max_permille: u16_at(26),
            resp_us: u32_at(28),
            requests: u32_at(32),
            queue_x100: u16_at(36),
        }
    }
}

impl Fold for DiskPoint {
    fn fold(&mut self, other: &Self) {
        let (a, b) = (u64::from(self.secs), u64::from(other.secs));
        self.busy_permille = weighted(
            u64::from(self.busy_permille),
            a,
            u64::from(other.busy_permille),
            b,
        ) as u16;
        self.queue_x100 = weighted(
            u64::from(self.queue_x100),
            a,
            u64::from(other.queue_x100),
            b,
        ) as u16;
        self.resp_us = weighted(
            u64::from(self.resp_us),
            u64::from(self.requests),
            u64::from(other.resp_us),
            u64::from(other.requests),
        ) as u32;
        self.busy_max_permille = self.busy_max_permille.max(other.busy_max_permille);
        self.secs = self.secs.saturating_add(other.secs);
        self.read = self.read.saturating_add(other.read);
        self.write = self.write.saturating_add(other.write);
        self.requests = self.requests.saturating_add(other.requests);
        self.flags |= other.flags;
        if other.temp_c != NO_TEMP {
            self.temp_c = other.temp_c;
        }
    }

    fn covered(&self) -> u16 {
        self.secs
    }

    fn empty_at(at: u32) -> Self {
        Self {
            at,
            temp_c: NO_TEMP,
            ..Self::default()
        }
    }

    fn part(&self, at: u32, secs: u16) -> Self {
        let share = f64::from(secs) / f64::from(self.secs.max(1));
        let scale = |value: u64| (value as f64 * share).round() as u64;
        Self {
            at,
            secs,
            read: scale(self.read),
            write: scale(self.write),
            requests: scale(u64::from(self.requests)) as u32,
            ..*self
        }
    }

    fn set_spread(&mut self) {
        self.flags |= FLAG_SPREAD;
    }
}

impl Record for VolumePoint {
    const SIZE: usize = 24;
    const KIND: u16 = 3;

    fn at(&self) -> u32 {
        self.at
    }

    fn write(&self, out: &mut [u8]) {
        out[..4].copy_from_slice(&self.at.to_le_bytes());
        out[4..8].fill(0);
        out[8..16].copy_from_slice(&self.used.to_le_bytes());
        out[16..24].copy_from_slice(&self.total.to_le_bytes());
    }

    fn read(bytes: &[u8]) -> Self {
        let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]));
        Self {
            at: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            used: u64_at(8),
            total: u64_at(16),
        }
    }
}

impl Fold for VolumePoint {
    /// The newest reading wins: space is a level, not a flow.
    fn fold(&mut self, other: &Self) {
        if other.total > 0 {
            self.used = other.used;
            self.total = other.total;
        }
    }

    fn covered(&self) -> u16 {
        u16::from(self.total > 0)
    }

    fn empty_at(at: u32) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    fn part(&self, at: u32, _secs: u16) -> Self {
        Self { at, ..*self }
    }

    fn set_spread(&mut self) {}
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
