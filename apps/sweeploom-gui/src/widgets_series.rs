//! Time series charts (frozen, Add-on M0): the data types, the axis math and the downsampling.
//! The painter is in `widgets_series_paint.rs`.
//!
//! Points closer than a pixel are min/max-downsampled, so a one-second spike survives a 7-day view.
//! A `None` point, or a jump longer than twice `step_s`, breaks the line.

//!
//! Disks Activity (D4) and the metric modals (O) are the callers, so dead-code warnings are off for
//! the module.
#![allow(dead_code)]

use eframe::egui::Color32;

#[path = "widgets_series_paint.rs"]
mod paint;
#[cfg(test)]
#[path = "widgets_series_tests.rs"]
mod tests;

#[allow(unused_imports)] // The painter's first callers are Activity (D4) and the modals (O).
pub use paint::{plot_left, time_chart};

/// What the y axis measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 0 to 100 %.
    Percent,
    /// Bytes per second.
    BytesPerSec,
    /// Bytes.
    Bytes,
    /// Milliseconds.
    Millis,
    /// Degrees Celsius.
    Celsius,
    /// A plain count.
    Count,
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// A filled area with a line on top.
    Area,
    /// A solid line.
    Line,
    /// A dashed line.
    Dashed,
    /// A thin line of the maximum over a bucket (over an `Area` of the mean).
    MaxLine,
}

/// One series. Points are `(unix seconds, value)`; `None` is a gap.
pub struct Line<'a> {
    /// Name in the legend and the tooltip.
    pub label: &'a str,
    /// Color.
    pub color: Color32,
    /// Style.
    pub style: Style,
    /// The points, oldest first.
    pub points: &'a [(f64, Option<f32>)],
}

/// A horizontal reference line.
pub struct Threshold<'a> {
    /// Value on the y axis.
    pub value: f32,
    /// Color.
    pub color: Color32,
    /// Label at the right end.
    pub label: &'a str,
}

/// Everything one chart draws.
pub struct TimeChart<'a> {
    /// The series.
    pub lines: &'a [Line<'a>],
    /// Left edge, unix seconds.
    pub t0: f64,
    /// Right edge, unix seconds.
    pub t1: f64,
    /// Seconds between points; a longer jump breaks the line.
    pub step_s: f64,
    /// Fixed top of the y axis; `None` picks a nice maximum.
    pub y_max: Option<f32>,
    /// Unit of the y axis.
    pub unit: Unit,
    /// Reference lines.
    pub thresholds: &'a [Threshold<'a>],
    /// Vertical marks `(time, label)`, such as a scan.
    pub marks: &'a [(f64, &'a str)],
    /// A strip under the chart colored by load (busy percent).
    pub ribbon: Option<&'a [(f64, Option<f32>)]>,
}

/// What the pointer did in the chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChartEvent {
    /// Clicked at this time.
    Clicked(f64),
    /// Hovering at this time.
    Hovered(f64),
}

/// The smallest of 1, 2, 2.5, 5 times a power of ten that is at least `v`.
#[must_use]
pub fn nice_max(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 1.0;
    }
    let power = 10_f32.powf(v.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|candidate| *candidate >= v * 0.999_99)
        .unwrap_or(10.0 * power)
}

/// The smallest of 1, 2, 5 times a power of 1024 that is at least `v` (byte axes).
#[must_use]
pub fn nice_max_bytes(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 1.0;
    }
    let power = 1024_f32.powi((v.ln() / 1024_f32.ln()).floor() as i32);
    [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1024.0]
        .into_iter()
        .map(|m| m * power)
        .find(|candidate| *candidate >= v * 0.999_99)
        .unwrap_or(1024.0 * power)
}

/// A value with its unit: "42 %", "12.5 MB/s", "3.2 ms", "41 °C".
#[must_use]
pub fn unit_label(unit: Unit, value: f32) -> String {
    use crate::format::format_bytes;
    match unit {
        Unit::Percent => format!("{value:.0} %"),
        Unit::BytesPerSec => format!("{}/s", format_bytes(value.max(0.0) as u64)),
        Unit::Bytes => format_bytes(value.max(0.0) as u64),
        Unit::Millis => format!("{value:.1} ms"),
        Unit::Celsius => format!("{value:.0} °C"),
        Unit::Count if value >= 1_000_000.0 => format!("{:.1}M", value / 1e6),
        Unit::Count if value >= 1_000.0 => format!("{:.1}k", value / 1e3),
        Unit::Count => format!("{value:.0}"),
    }
}

/// Five ticks from 0 to `max` with labels in `unit`.
#[must_use]
pub fn y_ticks(max: f32, unit: Unit) -> Vec<(f32, String)> {
    (0..=4)
        .map(|i| {
            let value = max * i as f32 / 4.0;
            (value, unit_label(unit, value))
        })
        .collect()
}

/// Days since 1970-01-01 to (year, month, day), civil calendar.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400) + i64::from(month <= 2), month, day)
}

/// Time ticks for a chart `width` points wide in a zone `utc_offset_s` seconds east of UTC:
/// seconds for a minute, "14:00" for a day, "Mon 8" at midnights for a week.
#[must_use]
pub fn t_ticks_in(t0: f64, t1: f64, width: f32, utc_offset_s: i64) -> Vec<(f64, String)> {
    const STEPS: [i64; 16] = [
        5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 10_800, 21_600, 43_200, 86_400,
    ];
    let span = (t1 - t0).max(1.0);
    let want = f64::from((width / 90.0).max(2.0));
    let step = STEPS
        .into_iter()
        .find(|s| span / (*s as f64) <= want)
        .unwrap_or(86_400);
    let first = ((t0 as i64 + utc_offset_s).div_euclid(step) + 1) * step - utc_offset_s;
    (0..)
        .map(|i| first + i * step)
        .take_while(|t| (*t as f64) <= t1)
        .map(|t| {
            let local = t + utc_offset_s;
            let (day_s, days) = (local.rem_euclid(86_400), local.div_euclid(86_400));
            let (h, m, s) = (day_s / 3600, day_s % 3600 / 60, day_s % 60);
            let label = if span <= 600.0 {
                format!("{h:02}:{m:02}:{s:02}")
            } else if step < 86_400 && span <= 3.0 * 86_400.0 {
                format!("{h:02}:{m:02}")
            } else {
                const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                let (_, _, day) = civil(days);
                format!("{} {day}", NAMES[((days + 4).rem_euclid(7)) as usize])
            };
            (t as f64, label)
        })
        .collect()
}

/// [`t_ticks_in`] in the local time zone.
#[must_use]
pub fn t_ticks(t0: f64, t1: f64, width: f32) -> Vec<(f64, String)> {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t0.max(0.0));
    t_ticks_in(t0, t1, width, sweeploom_network::local_utc_offset_secs(at))
}

/// Reduce `points` to at most `buckets` entries, keeping the minimum and maximum of each bucket, so
/// that a single-point spike stays visible. A bucket with no value is `None`.
#[must_use]
pub fn minmax_downsample(
    points: &[(f64, Option<f32>)],
    buckets: usize,
) -> Vec<(f64, Option<(f32, f32)>)> {
    if buckets == 0 || points.is_empty() {
        return Vec::new();
    }
    if points.len() <= buckets {
        return points
            .iter()
            .map(|(t, v)| (*t, v.map(|v| (v, v))))
            .collect();
    }
    (0..buckets)
        .map(|b| {
            let (lo, hi) = (b * points.len() / buckets, (b + 1) * points.len() / buckets);
            let slice = &points[lo..hi.max(lo + 1)];
            let values = slice.iter().filter_map(|(_, v)| *v);
            let range = values.fold(None, |acc: Option<(f32, f32)>, v| {
                Some(acc.map_or((v, v), |(a, b)| (a.min(v), b.max(v))))
            });
            (slice[slice.len() / 2].0, range)
        })
        .collect()
}

/// Split `points` into runs without gaps: a `None` or a jump longer than `2 * step_s` ends a run.
#[must_use]
pub fn runs(points: &[(f64, Option<f32>)], step_s: f64) -> Vec<Vec<(f64, f32)>> {
    let mut out: Vec<Vec<(f64, f32)>> = Vec::new();
    let mut last: Option<f64> = None;
    for (t, value) in points {
        let Some(value) = value else {
            last = None;
            continue;
        };
        if last.is_none_or(|prev| t - prev > 2.0 * step_s) {
            out.push(Vec::new());
        }
        if let Some(run) = out.last_mut() {
            run.push((*t, *value));
        }
        last = Some(*t);
    }
    out
}
