//! Spike and trend detection (A.4 of the spec). Pure: no clock, no I/O.
//!
//! A spike needs a ready baseline, `z >= z_min`, `x >= R * typical` and `x >= floor`, for two
//! points in a row or once at four times the ratio. A trend is the early warning: Mann-Kendall
//! and Theil-Sen over the last ten points, forecast to cross the spike line within the horizon.

use super::baseline::{Bucket, x_of, y_of};

/// Points the trend looks at.
pub(super) const TREND_POINTS: usize = 10;
/// Mann-Kendall S a trend needs (n = 10: z ~= 1.79).
pub(super) const MK_MIN: i32 = 21;
/// New evidence at most this often per app and metric, ms.
pub(super) const COOLDOWN_MS: u64 = 10 * 60 * 1000;

/// What one metric of one app needs to be judged.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ask<'h> {
    /// Rate of the point.
    pub x: f32,
    /// Rates of the last points, oldest first, ending with `x`.
    pub hist: &'h [f32],
    /// The baseline bucket, when ready.
    pub base: Option<&'h Bucket>,
    /// Log-space scale.
    pub s: f32,
    /// Absolute floor.
    pub floor: f32,
    /// Floor while learning; `None`: never alone.
    pub learn_floor: Option<f32>,
    /// `(z, R)` of the sensitivity.
    pub sens: (f32, f32),
    /// A shape or the removable escalator holds (learning apps need one).
    pub escalated: bool,
    /// Warn early.
    pub trend: bool,
    /// Trend horizon in points.
    pub horizon: f32,
}

/// What came out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hit {
    /// A spike: typical rate and z when the baseline is ready.
    Spike {
        /// Typical rate (0 while learning).
        typical: f32,
        /// z score (0 while learning).
        z: f32,
        /// One point was enough (x >= 4 R T).
        fast: bool,
        /// The app is still learning.
        learning: bool,
    },
    /// Climbing toward the spike line.
    Trend {
        /// The spike line.
        line: f32,
        /// Typical rate.
        typical: f32,
    },
}

/// Per app and metric state between points.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Track {
    /// The last point was over the line.
    pub over: bool,
    /// The last point passed the trend gates (a trend needs two in a row).
    pub climb: bool,
    /// Last spike evidence, unix ms.
    pub spike_ms: Option<u64>,
    /// Last trend evidence, unix ms.
    pub trend_ms: Option<u64>,
}

/// The spike line and the typical rate of a ready bucket.
pub(super) fn line(base: &Bucket, s: f32, floor: f32, (z, r): (f32, f32)) -> (f32, f32) {
    let typical = x_of(base.mu, s).max(0.0);
    let by_z = x_of(base.mu + z * base.sd(), s);
    (floor.max(r * typical).max(by_z), typical)
}

/// Mann-Kendall S.
pub(super) fn mann_kendall(ys: &[f32]) -> i32 {
    let mut s = 0;
    for (i, a) in ys.iter().enumerate() {
        for b in &ys[i + 1..] {
            s += match b.partial_cmp(a) {
                Some(std::cmp::Ordering::Greater) => 1,
                Some(std::cmp::Ordering::Less) => -1,
                _ => 0,
            };
        }
    }
    s
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        f32::midpoint(values[mid - 1], values[mid])
    }
}

/// Theil-Sen slope: the median of the pair slopes.
pub(super) fn theil_sen(ys: &[f32]) -> f32 {
    let mut slopes = Vec::with_capacity(ys.len() * ys.len() / 2);
    for (i, a) in ys.iter().enumerate() {
        for (j, b) in ys.iter().enumerate().skip(i + 1) {
            slopes.push((b - a) / (j - i) as f32);
        }
    }
    median(&mut slopes)
}

/// The trend gates 2 to 4 on the last ten `y` values. A trend is raised when they hold on two
/// points in a row, as a spike needs two points over the line.
pub(super) fn climbing(ys: &[f32], y_line: f32, horizon: f32) -> bool {
    if ys.len() < TREND_POINTS || mann_kendall(ys) < MK_MIN {
        return false;
    }
    let mut first: Vec<f32> = ys[..5].to_vec();
    let first = median(&mut first);
    if ys[ys.len() - 3..].iter().any(|y| *y < first) {
        return false;
    }
    let slope = theil_sen(ys);
    slope > 0.0 && ys[ys.len() - 1] + slope * horizon >= y_line
}

/// Judge one point. Updates `track` and returns what fired; the caller applies the cooldown.
/// Also returns whether the point was over the spike line (so it is not learned).
pub(super) fn judge(track: &mut Track, ask: &Ask<'_>) -> (Option<Hit>, bool) {
    if !ask.x.is_finite() {
        track.over = false;
        track.climb = false;
        return (None, false);
    }
    let Some(base) = ask.base else {
        return learning(track, ask);
    };
    let r = ask.sens.1;
    let (line, typical) = line(base, ask.s, ask.floor, ask.sens);
    let over = ask.x >= line;
    let was = std::mem::replace(&mut track.over, over);
    let climbed = std::mem::replace(&mut track.climb, false);
    if over {
        // One point is enough only far past the line: for an app whose usual rate is about
        // zero, `4 R typical` is about zero too, and every point over the line would count.
        let fast = ask.x >= (4.0 * r * typical).max(4.0 * line);
        if was || fast {
            let z = (y_of(ask.x, ask.s) - base.mu) / base.sd();
            let hit = Hit::Spike {
                typical,
                z,
                fast: fast && !was,
                learning: false,
            };
            return (Some(hit), true);
        }
        return (None, true);
    }
    if !ask.trend || ask.x < ask.floor / 2.0 || ask.hist.len() < TREND_POINTS {
        return (None, false);
    }
    let ys: Vec<f32> = ask.hist[ask.hist.len() - TREND_POINTS..]
        .iter()
        .map(|x| y_of(*x, ask.s))
        .collect();
    track.climb = climbing(&ys, y_of(line, ask.s), ask.horizon);
    let hit = (track.climb && climbed).then_some(Hit::Trend { line, typical });
    (hit, false)
}

fn learning(track: &mut Track, ask: &Ask<'_>) -> (Option<Hit>, bool) {
    let Some(floor) = ask.learn_floor else {
        track.over = false;
        return (None, false);
    };
    let over = ask.x >= floor && ask.escalated;
    let was = std::mem::replace(&mut track.over, over);
    let fast = ask.x >= 4.0 * floor;
    let hit = (over && (was || fast)).then_some(Hit::Spike {
        typical: 0.0,
        z: 0.0,
        fast: fast && !was,
        learning: true,
    });
    (hit, ask.x >= floor)
}

/// Apply the cooldown and the trend-after-spike rule. True when the hit may become evidence.
pub(super) fn allowed(track: &mut Track, hit: &Hit, now_ms: u64) -> bool {
    let recent = |at: Option<u64>| at.is_some_and(|at| now_ms.saturating_sub(at) < COOLDOWN_MS);
    match hit {
        Hit::Spike { .. } => {
            if recent(track.spike_ms) {
                return false;
            }
            track.spike_ms = Some(now_ms);
            true
        }
        Hit::Trend { .. } => {
            if recent(track.spike_ms) || recent(track.trend_ms) {
                return false;
            }
            track.trend_ms = Some(now_ms);
            true
        }
    }
}

/// A trend for this app and metric came within 10 minutes before `now_ms`.
pub(super) fn warned(track: &Track, now_ms: u64) -> Option<u64> {
    track
        .trend_ms
        .filter(|at| now_ms.saturating_sub(*at) < COOLDOWN_MS)
}

#[cfg(test)]
#[path = "tests_detect.rs"]
mod tests;
