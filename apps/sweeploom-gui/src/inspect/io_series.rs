//! Read and write rates over the last five minutes. Pure: no egui, no threads.
//!
//! Probe totals give exact rates once the modal is open. History deltas fill
//! the time before that, but only when the OS let the sampler read the process.

use std::collections::BTreeMap;

use sweeploom_core::ProcessKey;
use sweeploom_history::HistoryStore;

/// Width of the graph in time.
pub(super) const WINDOW_S: f64 = 300.0;

/// Cumulative totals read `age` seconds ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sample {
    pub age: f64,
    pub read: u64,
    pub write: u64,
}

/// Bytes per second that applied `age` seconds ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rate {
    pub age: f64,
    pub read: f64,
    pub write: f64,
}

/// Graph columns, oldest first, with the covered span.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Series {
    pub read: Vec<f32>,
    pub write: Vec<f32>,
    pub span: f64,
    pub peak: f32,
}

/// Rates between consecutive cumulative samples, oldest first.
pub(super) fn probe_rates(samples: &[Sample]) -> Vec<Rate> {
    samples
        .windows(2)
        .filter_map(|pair| {
            let dt = pair[0].age - pair[1].age;
            (dt > 0.0).then(|| Rate {
                age: pair[1].age,
                read: pair[1].read.saturating_sub(pair[0].read) as f64 / dt,
                write: pair[1].write.saturating_sub(pair[0].write) as f64 / dt,
            })
        })
        .collect()
}

/// Rates from the sampler's per-sample byte deltas, summed over `keys`.
pub(super) fn history_rates(history: &HistoryStore, keys: &[ProcessKey], now_ms: u64) -> Vec<Rate> {
    let mut by_time: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
    for key in keys {
        let Some(ring) = history.get(*key) else {
            continue;
        };
        for sample in ring.io.iter() {
            let slot = by_time.entry(sample.at_unix_ms).or_default();
            slot.0 = slot.0.saturating_add(sample.read);
            slot.1 = slot.1.saturating_add(sample.write);
        }
    }
    let rows: Vec<(u64, (u64, u64))> = by_time.into_iter().collect();
    rows.windows(2)
        .filter_map(|pair| {
            let dt = (pair[1].0 - pair[0].0) as f64 / 1000.0;
            (dt > 0.0).then(|| Rate {
                age: now_ms.saturating_sub(pair[1].0) as f64 / 1000.0,
                read: (pair[1].1).0 as f64 / dt,
                write: (pair[1].1).1 as f64 / dt,
            })
        })
        .collect()
}

/// History before the first probe rate, then probe rates, inside the window.
pub(super) fn merge(history: Vec<Rate>, probe: Vec<Rate>) -> Vec<Rate> {
    let cut = probe.first().map_or(0.0, |rate| rate.age);
    let mut all: Vec<Rate> = history
        .into_iter()
        .filter(|rate| rate.age > cut)
        .chain(probe)
        .filter(|rate| rate.age <= WINDOW_S)
        .collect();
    all.sort_by(|a, b| b.age.total_cmp(&a.age));
    all
}

/// Spread `rates` over `buckets` columns across their span. A column with no
/// sample repeats the one before it.
pub(super) fn resample(rates: &[Rate], buckets: usize) -> Series {
    let Some(oldest) = rates.first() else {
        return Series::default();
    };
    let span = oldest.age.clamp(1.0, WINDOW_S);
    let mut sums = vec![(0.0_f64, 0.0_f64, 0_u32); buckets];
    for rate in rates {
        let t = ((span - rate.age.min(span)) / span).clamp(0.0, 1.0);
        let at = ((t * buckets as f64) as usize).min(buckets - 1);
        sums[at].0 += rate.read;
        sums[at].1 += rate.write;
        sums[at].2 += 1;
    }
    let mut series = Series {
        span,
        ..Series::default()
    };
    let mut last = (0.0_f64, 0.0_f64);
    for (read, write, count) in sums {
        if count > 0 {
            last = (read / f64::from(count), write / f64::from(count));
        }
        series.read.push(last.0 as f32);
        series.write.push(last.1 as f32);
    }
    series.peak = series
        .read
        .iter()
        .chain(series.write.iter())
        .copied()
        .fold(0.0, f32::max);
    series
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};
    use sweeploom_core::ProcessSnapshot;

    fn sample(age: f64, read: u64, write: u64) -> Sample {
        Sample { age, read, write }
    }

    #[test]
    fn probe_rates_divide_deltas_by_elapsed_time() {
        let rates = probe_rates(&[
            sample(4.0, 0, 0),
            sample(2.0, 2000, 400),
            sample(0.0, 2000, 400),
        ]);
        assert_eq!(rates.len(), 2);
        assert_eq!(
            (rates[0].age, rates[0].read, rates[0].write),
            (2.0, 1000.0, 200.0)
        );
        assert_eq!(rates[1].read, 0.0);
        // A counter that went backwards is a reset, not negative traffic.
        let reset = probe_rates(&[sample(2.0, 900, 900), sample(0.0, 10, 10)]);
        assert_eq!(reset[0].read, 0.0);
    }

    #[test]
    fn history_rates_sum_the_scope() {
        let mut store = HistoryStore::default();
        let at = UNIX_EPOCH + Duration::from_secs(100);
        let mut one = dummy(1);
        let mut two = dummy(2);
        for step in 0..3 {
            one.disk_read_delta = 1000;
            two.disk_read_delta = 3000;
            two.disk_write_delta = 500;
            store.record(
                &[one.clone(), two.clone()],
                at + Duration::from_secs(step * 2),
            );
        }
        let keys = [one.key, two.key];
        let rates = history_rates(&store, &keys, 106_000);
        assert_eq!(rates.len(), 2);
        assert_eq!((rates[1].read, rates[1].write), (2000.0, 250.0));
        assert_eq!(rates[1].age, 2.0);
        assert!(history_rates(&store, &[], 106_000).is_empty());
    }

    #[test]
    fn merge_keeps_history_only_before_the_probe() {
        let old = |age| Rate {
            age,
            read: 1.0,
            write: 0.0,
        };
        let merged = merge(
            vec![old(50.0), old(20.0), old(5.0)],
            vec![old(10.0), old(5.0)],
        );
        let ages: Vec<f64> = merged.iter().map(|rate| rate.age).collect();
        assert_eq!(ages, vec![50.0, 20.0, 10.0, 5.0]);
        assert!(merge(vec![old(400.0)], Vec::new()).is_empty());
    }

    #[test]
    fn resample_fills_every_column_and_finds_the_peak() {
        let rates = [
            Rate {
                age: 60.0,
                read: 100.0,
                write: 0.0,
            },
            Rate {
                age: 30.0,
                read: 0.0,
                write: 700.0,
            },
            Rate {
                age: 0.0,
                read: 50.0,
                write: 0.0,
            },
        ];
        let series = resample(&rates, 6);
        assert_eq!(series.read.len(), 6);
        assert_eq!(series.span, 60.0);
        assert_eq!(series.peak, 700.0);
        assert_eq!(series.read[0], 100.0);
        // Columns between samples repeat the previous value.
        assert_eq!(series.read[1], 100.0);
        assert_eq!(*series.read.last().unwrap(), 50.0);
        assert_eq!(resample(&[], 6), Series::default());
    }

    fn dummy(pid: u32) -> ProcessSnapshot {
        let mut process = crate::inspect::fixtures::process(pid, "node");
        process.key = ProcessKey::new(pid, Some(UNIX_EPOCH + Duration::from_secs(1)));
        process
    }
}
