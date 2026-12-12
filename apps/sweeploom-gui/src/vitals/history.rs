//! Host history: the 48-byte `HostPoint` record (spec 7.2), its folding rules and the series the
//! charts draw. Only machine aggregates are kept: no process names, paths, addresses or SSIDs.

use sweeploom_history::ringfile::{Record, Ring};
use sweeploom_history::tiered::Fold;

use super::Range;

/// Points of a live (fast) ring that the Recent range keeps.
pub(super) const FAST: usize = 600;
/// One record per minute for a day.
pub(super) const MINUTES: usize = 1440;
/// One record per hour for four weeks.
pub(super) const HOURS: usize = 672;

/// Flag: spread over a long interval.
const SPREAD: u8 = 1;
/// Flag: the GPU was read.
pub(super) const HAS_GPU: u8 = 2;

/// One host point: averages over `secs`, maxima, bytes moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HostPoint {
    /// Unix seconds (end of the sample for live points, bucket start for minutes and hours).
    pub at: u32,
    /// Seconds covered.
    pub secs: u16,
    /// `SPREAD`, `HAS_GPU`.
    pub flags: u8,
    /// Average CPU load x 100.
    pub cpu_avg_x100: u16,
    /// Highest CPU load x 100.
    pub cpu_max_x100: u16,
    /// Memory in use, MiB.
    pub mem_used_mb: u32,
    /// Installed memory seen by the OS, MiB.
    pub mem_total_mb: u32,
    /// Committed memory, MiB.
    pub commit_mb: u32,
    /// Page file or swap in use, MiB.
    pub swap_mb: u32,
    /// Bytes received over hardware interfaces.
    pub rx: u64,
    /// Bytes sent over hardware interfaces.
    pub tx: u64,
    /// Average GPU load x 100.
    pub gpu_avg_x100: u16,
    /// Highest GPU load x 100.
    pub gpu_max_x100: u16,
}

fn weighted(a: u64, wa: u64, b: u64, wb: u64) -> u64 {
    (a * wa + b * wb + (wa + wb) / 2)
        .checked_div(wa + wb)
        .unwrap_or(0)
}

impl Record for HostPoint {
    const SIZE: usize = 48;
    const KIND: u16 = 1;

    fn at(&self) -> u32 {
        self.at
    }

    fn write(&self, out: &mut [u8]) {
        out[..4].copy_from_slice(&self.at.to_le_bytes());
        out[4..6].copy_from_slice(&self.secs.to_le_bytes());
        out[6] = self.flags;
        out[7] = 0;
        out[8..10].copy_from_slice(&self.cpu_avg_x100.to_le_bytes());
        out[10..12].copy_from_slice(&self.cpu_max_x100.to_le_bytes());
        out[12..16].copy_from_slice(&self.mem_used_mb.to_le_bytes());
        out[16..20].copy_from_slice(&self.mem_total_mb.to_le_bytes());
        out[20..24].copy_from_slice(&self.commit_mb.to_le_bytes());
        out[24..28].copy_from_slice(&self.swap_mb.to_le_bytes());
        out[28..36].copy_from_slice(&self.rx.to_le_bytes());
        out[36..44].copy_from_slice(&self.tx.to_le_bytes());
        out[44..46].copy_from_slice(&self.gpu_avg_x100.to_le_bytes());
        out[46..48].copy_from_slice(&self.gpu_max_x100.to_le_bytes());
    }

    fn read(bytes: &[u8]) -> Self {
        let get = |at: usize, n: usize| {
            let mut raw = [0_u8; 8];
            if let Some(src) = bytes.get(at..at + n) {
                raw[..n].copy_from_slice(src);
            }
            u64::from_le_bytes(raw)
        };
        Self {
            at: get(0, 4) as u32,
            secs: get(4, 2) as u16,
            flags: get(6, 1) as u8,
            cpu_avg_x100: get(8, 2) as u16,
            cpu_max_x100: get(10, 2) as u16,
            mem_used_mb: get(12, 4) as u32,
            mem_total_mb: get(16, 4) as u32,
            commit_mb: get(20, 4) as u32,
            swap_mb: get(24, 4) as u32,
            rx: get(28, 8),
            tx: get(36, 8),
            gpu_avg_x100: get(44, 2) as u16,
            gpu_max_x100: get(46, 2) as u16,
        }
    }
}

impl Fold for HostPoint {
    fn fold(&mut self, other: &Self) {
        let (a, b) = (u64::from(self.secs), u64::from(other.secs));
        let avg16 = |x: u16, y: u16| weighted(u64::from(x), a, u64::from(y), b) as u16;
        let avg32 = |x: u32, y: u32| weighted(u64::from(x), a, u64::from(y), b) as u32;
        self.cpu_avg_x100 = avg16(self.cpu_avg_x100, other.cpu_avg_x100);
        self.gpu_avg_x100 = avg16(self.gpu_avg_x100, other.gpu_avg_x100);
        self.mem_used_mb = avg32(self.mem_used_mb, other.mem_used_mb);
        self.mem_total_mb = self.mem_total_mb.max(other.mem_total_mb);
        self.commit_mb = avg32(self.commit_mb, other.commit_mb);
        self.swap_mb = avg32(self.swap_mb, other.swap_mb);
        self.cpu_max_x100 = self.cpu_max_x100.max(other.cpu_max_x100);
        self.gpu_max_x100 = self.gpu_max_x100.max(other.gpu_max_x100);
        self.rx = self.rx.saturating_add(other.rx);
        self.tx = self.tx.saturating_add(other.tx);
        self.secs = self.secs.saturating_add(other.secs);
        self.flags |= other.flags;
    }

    fn covered(&self) -> u16 {
        self.secs
    }

    fn empty_at(at: u32) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    fn part(&self, at: u32, secs: u16) -> Self {
        let share = f64::from(secs) / f64::from(self.secs.max(1));
        Self {
            at,
            secs,
            rx: (self.rx as f64 * share).round() as u64,
            tx: (self.tx as f64 * share).round() as u64,
            ..*self
        }
    }

    fn set_spread(&mut self) {
        self.flags |= SPREAD;
    }
}

/// Copies of the three rings, as the UI draws them.
#[derive(Clone, Debug)]
pub(crate) struct Rings {
    /// Live points.
    pub fast: Ring<HostPoint>,
    /// Per minute.
    pub minute: Ring<HostPoint>,
    /// Per hour.
    pub hour: Ring<HostPoint>,
}

impl Default for Rings {
    fn default() -> Self {
        Self {
            fast: Ring::new(FAST),
            minute: Ring::new(MINUTES),
            hour: Ring::new(HOURS),
        }
    }
}

/// A value of a point: `None` is a gap.
pub(crate) type Pick = fn(&HostPoint) -> Option<f32>;

/// CPU average, percent.
pub(crate) fn cpu(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then(|| f32::from(p.cpu_avg_x100) / 100.0)
}
/// CPU maximum, percent.
pub(crate) fn cpu_max(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then(|| f32::from(p.cpu_max_x100) / 100.0)
}
/// Memory in use, bytes.
pub(crate) fn mem(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then_some(p.mem_used_mb as f32 * 1_048_576.0)
}
/// Committed memory, bytes.
pub(crate) fn commit(p: &HostPoint) -> Option<f32> {
    (p.secs > 0 && p.commit_mb > 0).then_some(p.commit_mb as f32 * 1_048_576.0)
}
/// Page file or swap in use, bytes.
pub(crate) fn swap(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then_some(p.swap_mb as f32 * 1_048_576.0)
}
/// Download rate, bytes per second.
pub(crate) fn down(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then(|| p.rx as f32 / f32::from(p.secs))
}
/// Upload rate, bytes per second.
pub(crate) fn up(p: &HostPoint) -> Option<f32> {
    (p.secs > 0).then(|| p.tx as f32 / f32::from(p.secs))
}
/// GPU average, percent.
pub(crate) fn gpu(p: &HostPoint) -> Option<f32> {
    (p.secs > 0 && p.flags & HAS_GPU != 0).then(|| f32::from(p.gpu_avg_x100) / 100.0)
}

impl Range {
    /// Seconds the range covers.
    pub(crate) const fn span_s(self) -> u32 {
        match self {
            Self::Recent => 600,
            Self::Day => 86_400,
            Self::Week => 7 * 86_400,
        }
    }

    /// A jump longer than this breaks the line.
    pub(crate) const fn step_s(self) -> f64 {
        match self {
            Self::Recent => 90.0,
            Self::Day => 120.0,
            Self::Week => 7_200.0,
        }
    }

    /// Label in the range control.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Recent => "10 min",
            Self::Day => "24 h",
            Self::Week => "7 days",
        }
    }
}

impl Rings {
    /// The ring a range reads.
    pub(crate) fn ring(&self, range: Range) -> &Ring<HostPoint> {
        match range {
            Range::Recent => &self.fast,
            Range::Day => &self.minute,
            Range::Week => &self.hour,
        }
    }

    /// `(time, value)` of one field over the range ending at `now`, sorted by time.
    pub(crate) fn series(&self, range: Range, now: u32, pick: Pick) -> Vec<(f64, Option<f32>)> {
        let from = now.saturating_sub(range.span_s());
        let mut out: Vec<(f64, Option<f32>)> = self
            .ring(range)
            .iter()
            .filter(|p| p.at >= from && p.at <= now + 120)
            .map(|p| (f64::from(p.at), pick(p)))
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Mean and peak of a field over the last `secs` of the live ring.
    pub(crate) fn recent_stats(&self, now: u32, secs: u32, pick: Pick) -> Option<(f32, f32)> {
        let values: Vec<f32> = self
            .fast
            .since(now.saturating_sub(secs))
            .filter_map(pick)
            .collect();
        let peak = values.iter().copied().fold(f32::MIN, f32::max);
        (!values.is_empty()).then(|| (values.iter().sum::<f32>() / values.len() as f32, peak))
    }

    /// Sum of received and sent bytes since `from` (minute ring).
    pub(crate) fn bytes_since(&self, from: u32) -> (u64, u64) {
        self.minute
            .since(from)
            .fold((0, 0), |(rx, tx), p| (rx + p.rx, tx + p.tx))
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
