//! Ranges, rows and the All-disks rules. Pure: nothing here reads a clock or a file.
//!
//! A disk's history is three rings (see `sweeploom_history::tiered`): the fast ring with one point
//! per reading (about 2 minutes at 1 s), the minute ring (24 h) and the hour ring (28 days). A
//! [`Row`] is one point of the picked ring, summed over the picked disks by the rules of the spec:
//! read and write add up, busy and queue are those of the busiest disk, response is weighted by
//! requests.

use std::collections::BTreeMap;

use sweeploom_disks::activity::{DiskPoint, NO_TEMP};
use sweeploom_history::ringfile::Ring;
use sweeploom_history::tiered::Tiered;

/// `DiskPoint::flags` bit: the platform gives no busy time or queue length (macOS).
pub(super) const FLAG_NO_LOAD: u8 = 2;
/// A temperature reading counts as current for this many seconds (the recorder reads every 5 min).
pub(super) const TEMP_FRESH_S: u32 = 600;

/// What the chart shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Range {
    /// The last 60 seconds, from the fast ring.
    #[default]
    Live,
    /// 24 hours, from the minute ring.
    Day,
    /// 7 days, from the hour ring.
    Week,
}

impl Range {
    /// Seconds the chart spans.
    pub(super) const fn span_s(self) -> u32 {
        match self {
            Self::Live => 60,
            Self::Day => 86_400,
            Self::Week => 7 * 86_400,
        }
    }

    /// Seconds between points of the ring this range reads.
    pub(super) const fn step_s(self) -> f64 {
        match self {
            Self::Live => 1.0,
            Self::Day => 60.0,
            Self::Week => 3600.0,
        }
    }
}

/// What the recorder knows about a disk besides its counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Info {
    /// Key in the counter source ("disk0", "nvme0n1").
    pub local: String,
    /// Name to show when the snapshot does not know the disk.
    pub name: String,
    /// Windows disk number.
    pub number: Option<u32>,
    /// Warning temperature.
    pub warn_c: Option<i16>,
    /// Critical temperature.
    pub crit_c: Option<i16>,
    /// A member of a pool or array: shown on its own, left out of "All disks".
    pub member: bool,
}

/// One disk's three rings as the screen draws them.
#[derive(Clone)]
pub(crate) struct Rings {
    /// Series key: the disk's unique id, or `local:<name>` until it is known.
    pub key: String,
    /// Facts about the disk.
    pub info: Info,
    /// Points as they were read.
    pub fast: Ring<DiskPoint>,
    /// One per minute, 24 h.
    pub minute: Ring<DiskPoint>,
    /// One per hour, 28 days.
    pub hour: Ring<DiskPoint>,
}

impl Rings {
    /// Empty rings of the usual sizes.
    pub(crate) fn new(key: String, info: Info) -> Self {
        Self {
            key,
            info,
            fast: Ring::new(120),
            minute: Ring::new(1440),
            hour: Ring::new(672),
        }
    }

    /// A copy of the recorder's rings.
    pub(crate) fn from_tiered(key: String, info: Info, tiered: &Tiered<DiskPoint>) -> Self {
        Self {
            key,
            info,
            fast: tiered.fast.clone(),
            minute: tiered.minute.clone(),
            hour: tiered.hour.clone(),
        }
    }

    /// Time of the newest point of the fast or minute ring.
    pub(crate) fn newest(&self) -> Option<u32> {
        let last = |ring: &Ring<DiskPoint>| ring.iter().next_back().map(|p| p.at);
        last(&self.fast).max(last(&self.minute))
    }

    /// The newest temperature and when it was read.
    pub(crate) fn temp(&self) -> Option<(i16, u32)> {
        let find = |ring: &Ring<DiskPoint>| {
            ring.iter()
                .rev()
                .find(|p| p.temp_c != NO_TEMP)
                .map(|p| (i16::from(p.temp_c), p.at))
        };
        find(&self.fast)
            .into_iter()
            .chain(find(&self.minute))
            .max_by_key(|(_, at)| *at)
    }

    pub(super) fn ring(&self, range: Range) -> &Ring<DiskPoint> {
        match range {
            Range::Live => &self.fast,
            Range::Day => &self.minute,
            Range::Week => &self.hour,
        }
    }
}

/// The disks one view draws: the picked one, or every disk that is not a pool or array member (every
/// disk when all of them are members, so the chart is never empty).
pub(crate) fn pick<'a>(all: &'a [Rings], disk: Option<&str>) -> Vec<&'a Rings> {
    if let Some(key) = disk {
        return all.iter().filter(|r| r.key == key).collect();
    }
    let loose: Vec<&Rings> = all.iter().filter(|r| !r.info.member).collect();
    if loose.is_empty() {
        all.iter().collect()
    } else {
        loose
    }
}

/// One point of the chart, summed over the picked disks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Row {
    /// Unix seconds.
    pub at: u32,
    /// Seconds of data (0: a gap).
    pub secs: u16,
    /// Bytes read per second.
    pub read_bps: f64,
    /// Bytes written per second.
    pub write_bps: f64,
    /// Busiest disk's busy share, 0 to 100.
    pub busy: Option<f32>,
    /// Request-weighted response in ms.
    pub resp_ms: Option<f32>,
    /// Longest queue of any disk.
    pub queue: Option<f32>,
}

impl Row {
    /// The point has data (a gap record has none).
    pub(super) fn covered(&self) -> bool {
        self.secs > 0
    }
}

#[derive(Default)]
struct Acc {
    row: Row,
    resp_sum: f64,
    requests: f64,
}

fn max_of(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

impl Acc {
    fn add(&mut self, p: &DiskPoint) {
        self.row.at = p.at;
        if p.secs == 0 {
            return;
        }
        let secs = f64::from(p.secs);
        self.row.secs = self.row.secs.max(p.secs);
        self.row.read_bps += p.read as f64 / secs;
        self.row.write_bps += p.write as f64 / secs;
        if p.flags & FLAG_NO_LOAD == 0 {
            let busy = f32::from(p.busy_permille) / 10.0;
            self.row.busy = max_of(self.row.busy, Some(busy));
            let queue = f32::from(p.queue_x100) / 100.0;
            self.row.queue = max_of(self.row.queue, Some(queue));
        }
        self.resp_sum += f64::from(p.resp_us) * f64::from(p.requests);
        self.requests += f64::from(p.requests);
    }

    fn finish(mut self) -> Row {
        if self.requests > 0.0 {
            self.row.resp_ms = Some((self.resp_sum / self.requests / 1000.0) as f32);
        }
        self.row
    }
}

/// The rows of `range` between `t0` and `t1` (unix seconds), oldest first.
pub(super) fn rows(picked: &[&Rings], range: Range, t0: u32, t1: u32) -> Vec<Row> {
    let mut by_time: BTreeMap<u32, Acc> = BTreeMap::new();
    for rings in picked {
        for point in rings.ring(range).since(t0).filter(|p| p.at <= t1) {
            by_time.entry(point.at).or_default().add(point);
        }
    }
    by_time.into_values().map(Acc::finish).collect()
}

#[path = "series_rollup.rs"]
mod rollup;
pub(super) use rollup::{Kpis, Stat, hottest, kpis, line};

#[cfg(test)]
#[path = "series_tests.rs"]
mod tests;
