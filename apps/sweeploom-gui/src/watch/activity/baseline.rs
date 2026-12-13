//! Baselines of one app's rates (A.3 of the spec): a log space, six 4-hour buckets of local time
//! plus one for the whole day, a winsorized running mean and variance, and a drift cap on both so
//! a slow ramp cannot teach the baseline a new normal within a day: the mean rises by at most
//! ln 2 a day and the spread at most doubles (never past [`MAX_SD`] by growth).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::Metric;

/// Buckets per metric: six of four hours, then `ALL`.
pub(super) const BUCKETS: usize = 7;
/// The whole-day bucket.
pub(super) const ALL: usize = 6;
/// Points a time-of-day bucket needs (30 active minutes).
pub(super) const READY_SLOT: u32 = 60;
/// Points the whole-day bucket needs.
pub(super) const READY_ALL: u32 = 120;
/// The smallest standard deviation, in log space.
pub(super) const MIN_SD: f32 = 0.25;
/// The spread a bucket may grow to by learning, in log space; a wider one learned elsewhere stays.
pub(super) const MAX_SD: f32 = 1.0;
const DAY_MS: u64 = 24 * 3600 * 1000;

/// One bucket: count, mean, variance, and the mean and variance at the start of the current day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Raw", into = "(u32, f32, f32, f32, u64, f32)")]
pub(super) struct Bucket {
    /// Points learned.
    pub n: u32,
    /// Mean of `y`.
    pub mu: f32,
    /// Variance of `y`.
    pub var: f32,
    /// `mu` when the current day started.
    pub day_mu: f32,
    /// When the current day started, unix ms.
    pub day_ms: u64,
    /// `var` when the current day started.
    pub day_var: f32,
}

/// A bucket on disk: older files have no `day_var`, which then starts at `var`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Raw {
    Now(u32, f32, f32, f32, u64, f32),
    Old(u32, f32, f32, f32, u64),
}

impl From<Raw> for Bucket {
    fn from(raw: Raw) -> Self {
        let (n, mu, var, day_mu, day_ms, day_var) = match raw {
            Raw::Now(n, mu, var, day_mu, day_ms, day_var) => (n, mu, var, day_mu, day_ms, day_var),
            Raw::Old(n, mu, var, day_mu, day_ms) => (n, mu, var, day_mu, day_ms, var),
        };
        let ok = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self {
            n,
            mu: ok(mu),
            var: ok(var).max(0.0),
            day_mu: ok(day_mu),
            day_ms,
            day_var: ok(day_var).max(0.0),
        }
    }
}

impl From<Bucket> for (u32, f32, f32, f32, u64, f32) {
    fn from(b: Bucket) -> Self {
        (b.n, b.mu, b.var, b.day_mu, b.day_ms, b.day_var)
    }
}

impl Bucket {
    /// Standard deviation, never below [`MIN_SD`].
    pub(super) fn sd(&self) -> f32 {
        self.var.sqrt().max(MIN_SD)
    }

    /// Learn one point that was not a spike.
    pub(super) fn update(&mut self, y: f32, now_ms: u64) {
        if self.n == 0 {
            *self = Self {
                n: 1,
                mu: y,
                var: 0.0,
                day_mu: y,
                day_ms: now_ms,
                day_var: 0.0,
            };
            return;
        }
        if now_ms.saturating_sub(self.day_ms) >= DAY_MS {
            self.day_mu = self.mu;
            self.day_var = self.var;
            self.day_ms = now_ms;
        }
        self.n = self.n.saturating_add(1);
        let a = (1.0 / self.n as f32).max(1.0 / 2000.0);
        let sd = self.sd();
        let yw = y.clamp(self.mu - 3.0 * sd, self.mu + 3.0 * sd);
        let d = yw - self.mu;
        self.mu += a * d;
        self.var = (1.0 - a) * (self.var + a * d * d);
        if self.n <= READY_SLOT {
            // Still a running mean: the cap starts once the bucket can judge.
            self.day_mu = self.mu;
            self.day_var = self.var;
            self.day_ms = now_ms;
        }
        self.mu = self.mu.min(self.day_mu + std::f32::consts::LN_2);
        // Points held at the winsor edge add 9 var each, so without a cap the spread, and with
        // it the spike line, would race upward under a ramp the mean cap already stopped.
        let grown = (4.0 * self.day_var).min(self.day_var.max(MAX_SD * MAX_SD));
        self.var = self.var.min(grown.max(MIN_SD * MIN_SD));
    }
}

/// The buckets of one metric.
pub(super) type MetricBase = [Bucket; BUCKETS];

/// The log-space scale of a metric: a tenth of its floor.
pub(super) fn scale(floor: f32) -> f32 {
    (floor / 10.0).max(1e-3)
}

/// `ln(1 + x / s)`.
pub(super) fn y_of(x: f32, s: f32) -> f32 {
    (x.max(0.0) / s).ln_1p()
}

/// The rate of a log-space value: `s * (exp(y) - 1)`.
pub(super) fn x_of(y: f32, s: f32) -> f32 {
    s * y.exp_m1()
}

/// The time-of-day bucket of `now`, for a zone `offset_secs` east of UTC.
pub(super) fn slot(now: SystemTime, offset_secs: i64) -> usize {
    let unix = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |gap| i64::try_from(gap.as_secs()).unwrap_or(0));
    let hour = (unix + offset_secs).rem_euclid(86_400) / 3600;
    usize::try_from(hour / 4).unwrap_or(0).min(5)
}

/// The bucket to judge with: the time-of-day bucket once ready, else the whole day once ready.
pub(super) fn pick(base: &MetricBase, slot: usize) -> Option<&Bucket> {
    if base[slot].n >= READY_SLOT {
        Some(&base[slot])
    } else if base[ALL].n >= READY_ALL {
        Some(&base[ALL])
    } else {
        None
    }
}

/// Learn one point in its time-of-day bucket and in the whole day.
pub(super) fn learn(base: &mut MetricBase, slot: usize, y: f32, now_ms: u64) {
    base[slot].update(y, now_ms);
    base[ALL].update(y, now_ms);
}

/// Everything learned about one app.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct ActorBase {
    /// Last point, unix ms (LRU order).
    pub seen_ms: u64,
    /// Buckets per metric.
    pub m: HashMap<Metric, MetricBase>,
}

/// Baselines of every app, at most `cap`.
#[derive(Debug, Default)]
pub(super) struct Bases {
    /// By actor key.
    pub map: HashMap<String, ActorBase>,
}

impl Bases {
    /// Buckets of one app and metric, created empty.
    pub(super) fn get_mut(&mut self, actor: &str, metric: Metric, now_ms: u64) -> &mut MetricBase {
        let base = self.map.entry(actor.to_owned()).or_default();
        base.seen_ms = now_ms;
        base.m.entry(metric).or_default()
    }

    /// Buckets of one app and metric.
    pub(super) fn get(&self, actor: &str, metric: Metric) -> Option<&MetricBase> {
        self.map.get(actor)?.m.get(&metric)
    }

    /// Keep the `cap` apps seen last.
    pub(super) fn cap(&mut self, cap: usize) {
        if self.map.len() <= cap {
            return;
        }
        let mut seen: Vec<u64> = self.map.values().map(|base| base.seen_ms).collect();
        seen.sort_unstable();
        let cut = seen[self.map.len() - cap];
        self.map.retain(|_, base| base.seen_ms >= cut);
        while self.map.len() > cap {
            let Some(oldest) = self.map.keys().next().cloned() else {
                break;
            };
            self.map.remove(&oldest);
        }
    }

    /// Forget one app ("Relearn this app's normal").
    pub(super) fn forget(&mut self, actor: &str) {
        self.map.remove(actor);
    }
}

#[cfg(test)]
#[path = "tests_baseline.rs"]
mod tests;
