//! When a volume fills up, from a straight line through the last 30 days. Pure.

use super::timefmt::month_year;

/// Days of history the line is fitted to.
const WINDOW_DAYS: f64 = 30.0;
/// The points must span at least this many days.
const MIN_SPAN_DAYS: f64 = 14.0;
/// And the line must explain this much of the variance.
const MIN_R2: f64 = 0.6;
/// A fill date further away than this is not shown.
const MAX_DAYS: f64 = 3.0 * 365.0;
const DAY: f64 = 86_400.0;

/// A fitted line and the date it reaches the volume's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Forecast {
    /// Growth of used space, in bytes per day.
    pub per_day: f64,
    /// Unix seconds when the line reaches the total size.
    pub full_at: f64,
    /// Share of the variance the line explains.
    pub r2: f64,
}

/// The forecast for `(unix seconds, used, total)` points, oldest first, or `None` unless every rule
/// holds: at least 14 days of points in the last 30, a positive slope, R² of 0.6 or more and a fill
/// date within three years.
pub(super) fn forecast(points: &[(f64, u64, u64)], now: f64) -> Option<Forecast> {
    let recent: Vec<&(f64, u64, u64)> = points
        .iter()
        .filter(|(t, _, total)| *total > 0 && now - *t <= WINDOW_DAYS * DAY)
        .collect();
    let (first, last) = (recent.first()?, recent.last()?);
    if recent.len() < 2 || (last.0 - first.0) / DAY < MIN_SPAN_DAYS {
        return None;
    }
    let days = |t: f64| (t - first.0) / DAY;
    let n = recent.len() as f64;
    let (sx, sy) = recent
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + days(p.0), y + p.1 as f64));
    let (mx, my) = (sx / n, sy / n);
    let sxx: f64 = recent.iter().map(|p| (days(p.0) - mx).powi(2)).sum();
    let sxy: f64 = recent
        .iter()
        .map(|p| (days(p.0) - mx) * (p.1 as f64 - my))
        .sum();
    let syy: f64 = recent.iter().map(|p| (p.1 as f64 - my).powi(2)).sum();
    if sxx <= 0.0 || syy <= 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let r2 = sxy * sxy / (sxx * syy);
    if slope <= 0.0 || r2 < MIN_R2 {
        return None;
    }
    let fitted_last = my + slope * (days(last.0) - mx);
    let left = last.2 as f64 - fitted_last;
    let ahead = left / slope;
    (left > 0.0 && ahead <= MAX_DAYS).then_some(Forecast {
        per_day: slope,
        full_at: last.0 + ahead * DAY,
        r2,
    })
}

/// "At the last 30 days' pace, C: would be full around May 2027."
pub(super) fn sentence(volume: &str, forecast: &Forecast, offset: i64) -> String {
    format!(
        "At the last 30 days' pace, {volume} would be full around {}.",
        month_year(forecast.full_at as i64, offset)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_796_904_000.0;
    const GB: u64 = 1 << 30;

    /// One point a day for `days` days ending now: `used = start + per_day * day + wobble`.
    fn line(days: u32, start: u64, per_day: i64, wobble: i64, total: u64) -> Vec<(f64, u64, u64)> {
        (0..days)
            .map(|d| {
                let back = f64::from(days - 1 - d);
                let w = if d % 2 == 0 { wobble } else { -wobble };
                let used = start as i64 + per_day * i64::from(d) + w;
                (NOW - back * DAY, used.max(0) as u64, total)
            })
            .collect()
    }

    #[test]
    fn a_steady_climb_gives_a_date() {
        let points = line(30, 400 * GB, GB as i64, 0, 500 * GB);
        let f = forecast(&points, NOW).expect("a forecast");
        assert!((f.per_day - GB as f64).abs() < 1e3);
        assert!(f.r2 > 0.99);
        // 500 - 429 = 71 days ahead.
        assert!(((f.full_at - NOW) / DAY - 71.0).abs() < 0.5);
        assert!(sentence("C:", &f, 0).contains("would be full around Feb 2027."));
    }

    #[test]
    fn fewer_than_14_days_of_points_hide_it() {
        assert!(forecast(&line(13, 100 * GB, GB as i64, 0, 500 * GB), NOW).is_none());
        assert!(forecast(&line(15, 100 * GB, GB as i64, 0, 500 * GB), NOW).is_some());
        assert!(forecast(&[], NOW).is_none());
    }

    #[test]
    fn points_older_than_30_days_do_not_count() {
        let mut old = line(60, 100 * GB, GB as i64, 0, 500 * GB);
        old.retain(|(t, ..)| NOW - *t > 31.0 * DAY || NOW - *t < 10.0 * DAY);
        assert!(forecast(&old, NOW).is_none(), "only 10 recent days remain");
    }

    #[test]
    fn a_flat_or_falling_line_hides_it() {
        assert!(forecast(&line(30, 100 * GB, 0, 0, 500 * GB), NOW).is_none());
        assert!(forecast(&line(30, 300 * GB, -(GB as i64), 0, 500 * GB), NOW).is_none());
    }

    #[test]
    fn a_noisy_line_under_r2_06_hides_it() {
        let noisy = line(30, 200 * GB, GB as i64 / 10, 20 * GB as i64, 500 * GB);
        assert!(forecast(&noisy, NOW).is_none());
        let tidy = line(30, 200 * GB, GB as i64, GB as i64 / 4, 500 * GB);
        assert!(forecast(&tidy, NOW).is_some());
    }

    #[test]
    fn a_date_beyond_three_years_hides_it() {
        let slow = line(30, 100 * GB, GB as i64 / 100, 0, 500 * GB);
        assert!(
            forecast(&slow, NOW).is_none(),
            "400 GB at 10 MB/day is 110 years"
        );
        let near = line(30, 100 * GB, GB as i64, 0, 1_000 * GB);
        assert!(forecast(&near, NOW).is_some());
    }

    #[test]
    fn a_full_volume_has_no_date_ahead() {
        let full = line(30, 480 * GB, GB as i64, 0, 500 * GB);
        assert!(forecast(&full, NOW).is_none(), "already past the total");
    }
}
