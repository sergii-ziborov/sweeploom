//! Folding points into minute and hour buckets. Frozen (M0).
//!
//! A point describes the `interval_s` seconds that ended at `point.at()`. The fast ring keeps points
//! as they come. Minute and hour buckets get the point split by seconds over the buckets it covers:
//! an interval up to 120 s is split exactly, 120 s to 15 min is spread over its minutes and flagged
//! (so coverage counts them), and a longer interval (sleep) or any counter reset is a gap.
//! Averages are weighted by covered seconds, maxima are the maximum of the finer points.

use crate::ringfile::{Record, Ring};

/// Longest interval that is split exactly.
const SPLIT_MAX_S: f32 = 120.0;
/// Longest interval that is spread; anything longer is a gap.
const SPREAD_MAX_S: f32 = 900.0;
/// A clock this far behind the newest bucket closes it.
const BACK_S: u32 = 120;

/// A record that buckets can merge.
pub trait Fold: Record {
    /// Merge `other` into `self`: add byte and request counts, weight averages by covered seconds,
    /// keep the larger maximum.
    fn fold(&mut self, other: &Self);
    /// Seconds of data this record covers.
    fn covered(&self) -> u16;
    /// An empty record for the bucket starting at `at` (covers nothing).
    fn empty_at(at: u32) -> Self;
    /// The part of this point that falls into the bucket starting at `at`: `secs` of its seconds,
    /// with the additive fields scaled by `secs / self.covered()`. Added to the contract of the
    /// spec because the split needs it; every implementor must keep maxima and averages as they are.
    fn part(&self, at: u32, secs: u16) -> Self;
    /// Mark the record as spread over a long interval.
    fn set_spread(&mut self);
}

/// What `push` did with a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// Split exactly over its minutes.
    Folded,
    /// Spread over its minutes and flagged.
    Spread,
    /// Dropped: too long an interval. A gap marks the minute.
    Gap,
}

/// The three rings of one series: live, per minute and per hour.
pub struct Tiered<R: Fold> {
    /// Points as they arrived, for the live chart.
    pub fast: Ring<R>,
    /// One record per minute.
    pub minute: Ring<R>,
    /// One record per hour.
    pub hour: Ring<R>,
    /// Bucket start of the newest minute record, while it still takes data.
    open: Option<u32>,
}

impl<R: Fold> Tiered<R> {
    /// Rings of `fast`, `minute` and `hour` records. The usual sizes: 120, 1440 and 672
    /// (volumes: 0, 0 and 2160).
    #[must_use]
    pub fn new(fast: usize, minute: usize, hour: usize) -> Self {
        Self {
            fast: Ring::new(fast),
            minute: Ring::new(minute),
            hour: Ring::new(hour),
            open: None,
        }
    }

    /// Add a point that covers the `interval_s` seconds before `point.at()`.
    pub fn push(&mut self, point: R, interval_s: f32) -> Pushed {
        let end = point.at();
        if interval_s.is_nan() || interval_s <= 0.0 || interval_s > SPREAD_MAX_S {
            self.gap(end);
            return Pushed::Gap;
        }
        if self.open.is_some_and(|open| end + BACK_S < open) {
            self.open = None;
        }
        self.fast.push(point);
        let secs = interval_s.round().max(1.0) as u32;
        let spread = interval_s > SPLIT_MAX_S;
        let start = end.saturating_sub(secs);
        let mut minute = start / 60;
        while minute * 60 < end {
            let (from, to) = (start.max(minute * 60), end.min(minute * 60 + 60));
            let mut part = point.part(minute * 60, u16::try_from(to - from).unwrap_or(60));
            if spread {
                part.set_spread();
            }
            self.add_minute(minute * 60, &part);
            self.add_hour(minute * 60 / 3600 * 3600, &part);
            minute += 1;
        }
        if spread {
            Pushed::Spread
        } else {
            Pushed::Folded
        }
    }

    /// Record a gap at `at`: an empty minute (the caller saw a counter reset or a long sleep).
    pub fn gap(&mut self, at: u32) {
        let minute = at / 60 * 60;
        self.add_minute(minute, &R::empty_at(minute));
        self.add_hour(minute / 3600 * 3600, &R::empty_at(minute / 3600 * 3600));
    }

    fn add_minute(&mut self, at: u32, part: &R) {
        if self.open == Some(at)
            && let Some(last) = self.minute.last_mut()
        {
            last.fold(part);
            return;
        }
        let mut fresh = R::empty_at(at);
        fresh.fold(part);
        self.minute.push(fresh);
        self.open = Some(at);
    }

    fn add_hour(&mut self, at: u32, part: &R) {
        if let Some(last) = self.hour.last_mut()
            && last.at() == at
        {
            last.fold(part);
            return;
        }
        let mut fresh = R::empty_at(at);
        fresh.fold(part);
        self.hour.push(fresh);
    }
}

#[cfg(test)]
#[path = "tiered_tests.rs"]
mod tests;
