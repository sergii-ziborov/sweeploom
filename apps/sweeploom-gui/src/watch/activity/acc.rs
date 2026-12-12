//! Points (A.2 of the spec): per-sample amounts summed per app, closed every ~30 s, and a ring of
//! the last 60 points per app. One `HashMap` pass per sample; no file-system calls.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::SystemTime;

use sweeploom_core::ProcessKey;

/// Metrics per point, in [`super::Metric::ALL`] order.
pub(super) const N: usize = 7;
/// Rates of one point; `NaN` where the metric was not measured.
pub(super) type Rates = [f32; N];
/// Points kept per app (30 minutes).
pub(super) const RING: usize = 60;
/// Apps kept.
pub(super) const MAX_ACTORS: usize = 512;
/// An app with no live process for this long is dropped, seconds.
const GONE_SECS: f64 = 1800.0;
/// A point closes after this many seconds...
const POINT_SECS: f32 = 25.0;
/// ...and this many samples.
const POINT_SAMPLES: u32 = 3;

/// One process's amounts in one sample: CPU %·s, MB, MB, MB, MB, conns·60, kids·60.
#[derive(Clone, Debug)]
pub(super) struct Input {
    /// Actor key.
    pub actor: String,
    /// The process.
    pub key: ProcessKey,
    /// When it started.
    pub started: Option<SystemTime>,
    /// Amounts; `NaN` when not measured.
    pub v: [f64; N],
}

#[derive(Debug, Default)]
struct Sums {
    v: [f64; N],
    measured: [bool; N],
    oldest: Option<SystemTime>,
    keys: Vec<ProcessKey>,
}

/// One closed point of one app.
#[derive(Clone, Debug)]
pub(super) struct Row {
    /// Actor key.
    pub actor: String,
    /// Rates.
    pub rates: Rates,
    /// Start of its oldest process.
    pub oldest: Option<SystemTime>,
    /// Its processes (at most 8).
    pub keys: Vec<ProcessKey>,
}

/// A closed point.
#[derive(Clone, Debug)]
pub(super) struct Closed {
    /// When it opened.
    pub start: SystemTime,
    /// Seconds it covered.
    pub elapsed: f32,
    /// One row per app.
    pub rows: Vec<Row>,
}

/// The point being filled.
#[derive(Debug, Default)]
pub(super) struct Acc {
    open: Option<(SystemTime, f32, u32)>,
    sums: HashMap<String, Sums>,
    skip: bool,
}

impl Acc {
    /// A gap, a hang or a background sample: drop the open point and skip the next.
    pub(super) fn break_point(&mut self) {
        self.open = None;
        self.sums.clear();
        self.skip = true;
    }

    /// Add one sample; returns the point it closed, if any.
    pub(super) fn add(&mut self, now: SystemTime, gap: f32, inputs: Vec<Input>) -> Option<Closed> {
        let start = now - std::time::Duration::from_secs_f32(gap.max(0.0));
        let open = self.open.get_or_insert((start, 0.0, 0));
        open.1 += gap;
        open.2 += 1;
        for input in inputs {
            let sums = self.sums.entry(input.actor).or_default();
            for (at, value) in input.v.iter().enumerate() {
                if value.is_finite() {
                    sums.v[at] += value;
                    sums.measured[at] = true;
                }
            }
            if let Some(started) = input.started {
                sums.oldest = Some(sums.oldest.map_or(started, |o| o.min(started)));
            }
            if sums.keys.len() < 8 {
                sums.keys.push(input.key);
            }
        }
        let (start, elapsed, samples) = *open;
        if elapsed < POINT_SECS || samples < POINT_SAMPLES {
            return None;
        }
        self.open = None;
        let sums = std::mem::take(&mut self.sums);
        if std::mem::replace(&mut self.skip, false) {
            return None;
        }
        let rows = sums
            .into_iter()
            .map(|(actor, sums)| Row {
                actor,
                rates: std::array::from_fn(|at| {
                    if sums.measured[at] {
                        (sums.v[at] / f64::from(elapsed)) as f32
                    } else {
                        f32::NAN
                    }
                }),
                oldest: sums.oldest,
                keys: sums.keys,
            })
            .collect();
        Some(Closed {
            start,
            elapsed,
            rows,
        })
    }
}

/// Cumulative network counters per process, turned into deltas.
#[derive(Debug, Default)]
pub(super) struct NetDeltas {
    last: HashMap<ProcessKey, (u64, u64)>,
    known: HashSet<ProcessKey>,
}

impl NetDeltas {
    /// MB sent and received since the last sample; `None` on the first sight or a reset.
    pub(super) fn delta(&mut self, key: ProcessKey, tx: u64, rx: u64) -> Option<(f64, f64)> {
        let before = self.last.insert(key, (tx, rx));
        let (t0, r0) = before?;
        (tx >= t0 && rx >= r0).then(|| ((tx - t0) as f64 / 1e6, (rx - r0) as f64 / 1e6))
    }

    /// Keep only live processes; returns the ones new in this sample (none on the first call).
    pub(super) fn live(&mut self, keys: &HashSet<ProcessKey>) -> HashSet<ProcessKey> {
        let fresh = if self.known.is_empty() {
            HashSet::new()
        } else {
            keys.difference(&self.known).copied().collect()
        };
        self.known.clone_from(keys);
        self.last.retain(|key, _| keys.contains(key));
        fresh
    }
}

/// The amounts of one sample, per process: CPU and disk from the snapshot, network deltas when
/// the OS counts bytes, new connections and new children per app (on its first process).
pub(super) fn inputs(view: &super::SampleView<'_>, net: &mut NetDeltas) -> Vec<Input> {
    let gap = f64::from(view.gap.max(0.0));
    let snaps: HashMap<ProcessKey, &sweeploom_core::ProcessSnapshot> =
        view.snapshot.processes.iter().map(|p| (p.key, p)).collect();
    let live: HashSet<ProcessKey> = view.procs.list.iter().map(|p| p.key).collect();
    let fresh = net.live(&live);
    let mut extra: HashMap<&str, (f64, f64)> = HashMap::new();
    let since = view.now - std::time::Duration::from_secs_f64(gap);
    for key in view.changed {
        let new = view.log.stamps(key).map_or(0, |stamps| {
            stamps
                .iter()
                .filter(|s| s.closed_after.is_none() && s.start > since)
                .count()
        });
        extra.entry(key.actor.as_str()).or_default().0 += new as f64 * 60.0;
    }
    for key in &fresh {
        let parent = view.procs.get(*key).and_then(|p| view.procs.parent(p));
        if let Some(parent) = parent {
            extra.entry(parent.actor_key.as_str()).or_default().1 += 60.0;
        }
    }
    let mut out = Vec::with_capacity(view.procs.list.len());
    for proc in &view.procs.list {
        let Some(snap) = snaps.get(&proc.key) else {
            continue;
        };
        let (up, down) = if snap.network.byte_rate_available {
            let (tx, rx) = (
                snap.network.observed_tx_bytes,
                snap.network.observed_rx_bytes,
            );
            net.delta(proc.key, tx, rx).unwrap_or((0.0, 0.0))
        } else {
            (f64::NAN, f64::NAN)
        };
        let (conns, kids) = extra.remove(proc.actor_key.as_str()).unwrap_or_default();
        out.push(Input {
            actor: proc.actor_key.clone(),
            key: proc.key,
            started: proc.started,
            v: [
                f64::from(snap.cpu_percent) * gap,
                snap.disk_read_delta as f64 / 1e6,
                snap.disk_write_delta as f64 / 1e6,
                up,
                down,
                conns,
                kids,
            ],
        });
    }
    out
}

/// The last 60 points per app.
#[derive(Debug, Default)]
pub(super) struct Hist {
    map: HashMap<String, VecDeque<(f64, Rates)>>,
}

impl Hist {
    /// Add a point at `secs` (unix seconds).
    pub(super) fn push(&mut self, actor: &str, secs: f64, rates: Rates) {
        let ring = self.map.entry(actor.to_owned()).or_default();
        ring.push_back((secs, rates));
        while ring.len() > RING {
            ring.pop_front();
        }
    }

    /// The last `n` rates of one metric, oldest first.
    pub(super) fn last(&self, actor: &str, metric: usize, n: usize) -> Vec<f32> {
        self.map.get(actor).map_or_else(Vec::new, |ring| {
            let skip = ring.len().saturating_sub(n);
            ring.iter().skip(skip).map(|(_, r)| r[metric]).collect()
        })
    }

    /// Every point of one app.
    pub(super) fn ring(&self, actor: &str) -> Option<&VecDeque<(f64, Rates)>> {
        self.map.get(actor)
    }

    /// Drop apps gone for 30 minutes, then the oldest beyond the cap.
    pub(super) fn prune(&mut self, now_secs: f64) {
        self.map.retain(|_, ring| {
            ring.back()
                .is_some_and(|(at, _)| now_secs - at <= GONE_SECS)
        });
        if self.map.len() > MAX_ACTORS {
            let mut last: Vec<f64> = self
                .map
                .values()
                .filter_map(|r| r.back())
                .map(|p| p.0)
                .collect();
            last.sort_by(f64::total_cmp);
            let cut = last[self.map.len() - MAX_ACTORS];
            self.map
                .retain(|_, ring| ring.back().is_some_and(|(at, _)| *at >= cut));
        }
    }

    /// Forget one app.
    pub(super) fn forget(&mut self, actor: &str) {
        self.map.remove(actor);
    }

    /// Apps held.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.map.len()
    }
}
