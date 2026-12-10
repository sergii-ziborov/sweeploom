//! ConnectLog: when connections to one destination started and how long they
//! lasted, per (actor, destination group, port, protocol). Feeds `net.beacon`.
//!
//! Only new outbound public connections are logged: not the ones already open
//! in SweepLoom's first sample. 2000 keys x 64 stamps, 30-minute retention.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, SystemTime};

use sweeploom_core::NetProto;

use super::procs::Procs;
use super::rules::public_remote;
use crate::netview::FlowHistory;

/// Keys kept.
pub(crate) const MAX_KEYS: usize = 2000;
/// Stamps per key.
pub(crate) const MAX_STAMPS: usize = 64;
/// How far back stamps reach.
pub(crate) const RETAIN: Duration = Duration::from_secs(30 * 60);

/// One logged connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stamp {
    /// Flow number.
    pub no: u32,
    /// First sample that showed it.
    pub start: SystemTime,
    /// Seconds from first sighting to the first sample without it.
    pub closed_after: Option<f32>,
    /// Observed sample gap when it was first seen, seconds.
    pub gap: f32,
}

/// What connections are grouped by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LogKey {
    /// Actor key.
    pub actor: String,
    /// Destination group.
    pub group: String,
    /// Remote port.
    pub port: u16,
    /// UDP rather than TCP.
    pub udp: bool,
}

#[derive(Default)]
struct Slot {
    stamps: VecDeque<Stamp>,
    used: u64,
}

/// The log.
#[derive(Default)]
pub(crate) struct ConnectLog {
    keys: HashMap<LogKey, Slot>,
    open: HashMap<u32, LogKey>,
    next_no: u32,
    tick: u64,
}

impl ConnectLog {
    /// Fold this sample's flows in. Returns the keys that changed.
    pub(crate) fn record(
        &mut self,
        flows: &FlowHistory,
        procs: &Procs,
        gap: f32,
        now: SystemTime,
    ) -> Vec<LogKey> {
        self.tick += 1;
        let mut changed = Vec::new();
        for record in flows.iter() {
            if record.no >= self.next_no && !record.preexisting && !record.is_closed() {
                let (Some(remote), Some(proc)) =
                    (public_remote(record), procs.get(record.key.owner))
                else {
                    continue;
                };
                let key = LogKey {
                    actor: proc.actor_key.clone(),
                    group: super::rules_net::dest_of(record, remote),
                    port: remote.port(),
                    udp: record.key.proto == NetProto::Udp,
                };
                let slot = self.keys.entry(key.clone()).or_default();
                slot.used = self.tick;
                slot.stamps.push_back(Stamp {
                    no: record.no,
                    start: record.first_seen,
                    closed_after: None,
                    gap,
                });
                while slot.stamps.len() > MAX_STAMPS {
                    slot.stamps.pop_front();
                }
                self.open.insert(record.no, key.clone());
                changed.push(key);
            } else if let Some(closed) = record.closed_at {
                let Some(key) = self.open.remove(&record.no) else {
                    continue;
                };
                let lasted = closed
                    .duration_since(record.first_seen)
                    .map_or(0.0, |gap| gap.as_secs_f32());
                if let Some(slot) = self.keys.get_mut(&key)
                    && let Some(stamp) = slot.stamps.iter_mut().find(|s| s.no == record.no)
                {
                    stamp.closed_after = Some(lasted);
                }
                changed.push(key);
            }
        }
        self.next_no = flows.next_no();
        self.prune(now);
        changed.sort_by(|a, b| (&a.actor, &a.group, a.port).cmp(&(&b.actor, &b.group, b.port)));
        changed.dedup();
        changed
    }

    fn prune(&mut self, now: SystemTime) {
        let fresh = |time: SystemTime| now.duration_since(time).map_or(true, |age| age <= RETAIN);
        for slot in self.keys.values_mut() {
            while slot.stamps.front().is_some_and(|stamp| !fresh(stamp.start)) {
                slot.stamps.pop_front();
            }
        }
        self.keys.retain(|_, slot| !slot.stamps.is_empty());
        if self.keys.len() > MAX_KEYS {
            let mut used: Vec<u64> = self.keys.values().map(|slot| slot.used).collect();
            used.sort_unstable();
            let cut = used[self.keys.len() - MAX_KEYS];
            self.keys.retain(|_, slot| slot.used >= cut);
        }
        let keys = &self.keys;
        self.open.retain(|_, key| keys.contains_key(key));
    }

    /// Stamps of one key, oldest first.
    pub(crate) fn stamps(&self, key: &LogKey) -> Option<&VecDeque<Stamp>> {
        self.keys.get(key).map(|slot| &slot.stamps)
    }
}

/// The beacon period: the smallest candidate gap `m` such that at least 80 %
/// of gaps fit `k = round(g/m)` (1..=4, missed beats fold into multiples)
/// within `0.15*m` plus the sampling gap, and at least half are single beats.
/// `m` must lie in `[max(10 s, 2 x largest sample gap), 15 min]`, and the
/// tolerance must stay under a third of `m`, or every gap would fit.
pub(crate) fn period(stamps: &[Stamp], max_gap: f32) -> Option<f32> {
    if stamps.len() < 2 {
        return None;
    }
    let start = stamps[0].start;
    let at = |stamp: &Stamp| {
        stamp
            .start
            .duration_since(start)
            .map_or(0.0, |gap| gap.as_secs_f32())
    };
    let gaps: Vec<(f32, f32)> = stamps
        .windows(2)
        .map(|pair| (at(&pair[1]) - at(&pair[0]), pair[0].gap.max(pair[1].gap)))
        .collect();
    let low = 10.0_f32.max(2.0 * max_gap);
    let mut candidates: Vec<f32> = gaps
        .iter()
        .map(|(gap, _)| *gap)
        .filter(|gap| (low..=900.0).contains(gap))
        .collect();
    candidates.sort_by(f32::total_cmp);
    candidates.dedup();
    candidates.into_iter().find_map(|m| {
        if 0.15 * m + max_gap > m / 3.0 {
            return None;
        }
        let mut fits = 0;
        let mut singles = 0;
        let mut folded = 0.0;
        for (gap, sample) in &gaps {
            let k = (gap / m).round();
            if (1.0..=4.0).contains(&k) && (gap - k * m).abs() <= 0.15 * m + sample {
                fits += 1;
                folded += gap / k;
                if k == 1.0 {
                    singles += 1;
                }
            }
        }
        let n = gaps.len();
        (fits * 5 >= n * 4 && singles * 2 >= n).then(|| folded / fits as f32)
    })
}

#[cfg(test)]
#[path = "connlog_tests.rs"]
mod tests;
