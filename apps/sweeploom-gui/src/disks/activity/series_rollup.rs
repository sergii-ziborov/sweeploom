//! The numbers the KPI tiles and the temperature line take from rows: the stat of one measure, the
//! five stats of a range, the hottest disk and a plottable line. Pure.

use super::{Range, Rings, Row, TEMP_FRESH_S};

/// One KPI: the value to show, the peak, and a spark.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::disks::activity) struct Stat {
    /// Now (Live) or the mean over the range.
    pub value: Option<f64>,
    /// The highest point.
    pub peak: Option<f64>,
    /// Up to 40 values, oldest first.
    pub spark: Vec<f32>,
}

/// The five KPIs that come from rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::disks::activity) struct Kpis {
    /// Bytes read per second.
    pub read: Stat,
    /// Bytes written per second.
    pub write: Stat,
    /// Busy share.
    pub busy: Stat,
    /// Response in ms.
    pub resp: Stat,
    /// Queue length.
    pub queue: Stat,
}

fn thin(values: &[Option<f64>]) -> Vec<f32> {
    let chunk = values.len().div_ceil(40).max(1);
    values
        .chunks(chunk)
        .map(|c| c.iter().flatten().sum::<f64>() as f32 / c.len() as f32)
        .collect()
}

fn stat(rows: &[Row], live: bool, of: impl Fn(&Row) -> Option<f64>) -> Stat {
    let values: Vec<Option<f64>> = rows.iter().map(|r| of(r).filter(|_| r.covered())).collect();
    let known: Vec<(f64, f64)> = rows
        .iter()
        .zip(&values)
        .filter_map(|(r, v)| v.map(|v| (v, f64::from(r.secs))))
        .collect();
    let weight: f64 = known.iter().map(|(_, w)| w).sum();
    let value = if live {
        known.last().map(|(v, _)| *v)
    } else if weight > 0.0 {
        Some(known.iter().map(|(v, w)| v * w).sum::<f64>() / weight)
    } else {
        None
    };
    Stat {
        value,
        peak: known
            .iter()
            .map(|(v, _)| *v)
            .fold(None, |a, v| Some(a.map_or(v, |a: f64| a.max(v)))),
        spark: thin(&values),
    }
}

/// The KPIs of `rows`: the newest value in Live, the second-weighted mean otherwise.
pub(in crate::disks::activity) fn kpis(rows: &[Row], range: Range) -> Kpis {
    let live = range == Range::Live;
    Kpis {
        read: stat(rows, live, |r| Some(r.read_bps)),
        write: stat(rows, live, |r| Some(r.write_bps)),
        busy: stat(rows, live, |r| r.busy.map(f64::from)),
        resp: stat(rows, live, |r| r.resp_ms.map(f64::from)),
        queue: stat(rows, live, |r| r.queue.map(f64::from)),
    }
}

/// The hottest picked disk with a reading no older than [`TEMP_FRESH_S`].
pub(in crate::disks::activity) fn hottest<'a>(
    picked: &[&'a Rings],
    now: u32,
) -> Option<(i16, &'a Rings)> {
    picked
        .iter()
        .filter_map(|r| {
            let (temp, at) = r.temp()?;
            (now.saturating_sub(at) <= TEMP_FRESH_S).then_some((temp, *r))
        })
        .max_by_key(|(temp, _)| *temp)
}

/// The `(time, value)` line of one measure; a gap or an unknown value is `None`.
pub(in crate::disks::activity) fn line(
    rows: &[Row],
    of: impl Fn(&Row) -> Option<f32>,
) -> Vec<(f64, Option<f32>)> {
    rows.iter()
        .map(|r| (f64::from(r.at), of(r).filter(|_| r.covered())))
        .collect()
}
