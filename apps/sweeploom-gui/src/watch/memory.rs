//! What Watch remembers between samples: first sightings, meta lookups,
//! CPU and write rates, secret touches. Every map is capped (spec W.5).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::ProcessKey;

use super::allow::Identity;

/// Entries per LRU map.
pub(crate) const LRU_CAP: usize = 4000;
/// How long `fresh` and the meta `created` window reach back.
pub(crate) const DAY: Duration = Duration::from_secs(24 * 3600);
/// A secret-file touch escalates network rules for this long.
pub(crate) const SECRET_WINDOW: Duration = Duration::from_secs(600);
/// An activity spike keeps an app in the hot file-batch set this long.
pub(crate) const NUDGE_WINDOW: Duration = Duration::from_secs(120);

/// Unix milliseconds.
pub(crate) fn ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |gap| u64::try_from(gap.as_millis()).unwrap_or(u64::MAX))
}

/// Back from unix milliseconds.
pub(crate) fn from_ms(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

/// A string-keyed map that drops its least recently used tenth when full.
#[derive(Clone, Debug)]
pub(crate) struct Lru<V> {
    map: HashMap<String, (V, u64)>,
    tick: u64,
    cap: usize,
}

impl<V> Default for Lru<V> {
    fn default() -> Self {
        Self::new(LRU_CAP)
    }
}

impl<V> Lru<V> {
    /// An empty map holding at most `cap` keys.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            tick: 0,
            cap,
        }
    }

    /// Look up and mark used.
    pub(crate) fn get(&mut self, key: &str) -> Option<&V> {
        self.tick += 1;
        let tick = self.tick;
        self.map.get_mut(key).map(|slot| {
            slot.1 = tick;
            &slot.0
        })
    }

    /// Look up without marking.
    pub(crate) fn peek(&self, key: &str) -> Option<&V> {
        self.map.get(key).map(|slot| &slot.0)
    }

    /// Insert or replace.
    pub(crate) fn insert(&mut self, key: String, value: V) {
        self.tick += 1;
        self.map.insert(key, (value, self.tick));
        if self.map.len() > self.cap {
            let mut ticks: Vec<u64> = self.map.values().map(|slot| slot.1).collect();
            ticks.sort_unstable();
            let cut = ticks[self.cap / 10];
            self.map.retain(|_, slot| slot.1 > cut);
        }
    }

    /// Number of keys.
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    /// Every entry, in no order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.map.iter().map(|(key, slot)| (key, &slot.0))
    }

    /// Drop everything.
    pub(crate) fn clear(&mut self) {
        self.map.clear();
    }
}

/// File-system facts about one exe, found by the meta pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExeMeta {
    /// Creation time, unix ms.
    pub created_ms: Option<u64>,
    /// Still on disk; `None` until checked.
    pub exists: Option<bool>,
    /// A sibling version folder of the same product exists.
    pub sibling: bool,
    /// When `exists` was last checked, unix ms.
    pub checked_ms: u64,
}

/// Smoothed CPU of one process.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ewma {
    /// Percent of one core.
    pub value: f32,
    /// Since when `value` has stayed at or above the hog line.
    pub above_since: Option<SystemTime>,
}

/// Everything remembered between samples.
#[derive(Default)]
pub(crate) struct Memory {
    /// Canonical exe → first seen, unix ms. Persisted.
    pub exe_seen: Lru<u64>,
    /// Product folder (versions normalised) → first seen, unix ms. Persisted.
    pub products: Lru<u64>,
    /// Canonical exe → meta facts.
    pub meta: Lru<ExeMeta>,
    /// Canonical folder → inside a project (a root marker above it).
    pub roots: Lru<bool>,
    /// `(name, exe)` → identity.
    pub idents: Lru<Identity>,
    /// Live processes only.
    pub cpu: HashMap<ProcessKey, Ewma>,
    /// Last five samples: did the process write >= 2 MB/s?
    pub writes: HashMap<ProcessKey, VecDeque<bool>>,
    /// Actor key → last secret-file finding.
    pub secrets: HashMap<String, SystemTime>,
    /// Apps put in the hot file-batch set by an activity spike, with the time they were nudged.
    pub nudged: HashMap<ProcessKey, SystemTime>,
    /// Ancestry, kept past the parents' exit.
    pub lineage: super::lineage::Lineage,
    /// Signature checks of program files.
    pub sigs: super::sigs::Sigs,
}

impl Memory {
    /// Note a sighting; returns the first-seen time.
    pub(crate) fn seen(map: &mut Lru<u64>, key: &str, now: SystemTime) -> SystemTime {
        if let Some(first) = map.get(key) {
            return from_ms(*first);
        }
        map.insert(key.to_owned(), ms(now));
        now
    }

    /// The exe is new: created and first seen within a day, product new too.
    /// Unknown creation time counts as not new.
    pub(crate) fn new_exe(&mut self, exe: &str, product: &str, now: SystemTime) -> bool {
        let recent = |time: SystemTime| now.duration_since(time).is_ok_and(|age| age < DAY);
        let created = self.meta.peek(exe).and_then(|meta| meta.created_ms);
        let first = Self::seen(&mut self.exe_seen, exe, now);
        let product = Self::seen(&mut self.products, product, now);
        created.is_some_and(|ms| recent(from_ms(ms))) && recent(first) && recent(product)
    }

    /// The actor touched a secret file within the window.
    pub(crate) fn touched_secret(&self, actor: &str, now: SystemTime) -> bool {
        self.secrets.get(actor).is_some_and(|at| {
            now.duration_since(*at)
                .is_ok_and(|age| age <= SECRET_WINDOW)
        })
    }

    /// Fold one CPU reading in, with the observed gap. 10-minute window.
    pub(crate) fn add_cpu(&mut self, key: ProcessKey, cpu: f32, gap: f32, now: SystemTime) {
        let alpha = (gap / 600.0).clamp(0.0, 1.0);
        let slot = self.cpu.entry(key).or_insert(Ewma {
            value: cpu,
            above_since: None,
        });
        slot.value += alpha * (cpu - slot.value);
        if slot.value >= 80.0 {
            slot.above_since.get_or_insert(now);
        } else {
            slot.above_since = None;
        }
    }

    /// A background sample went by without CPU readings: the busy window of
    /// every process is broken, so unobserved time is never counted as busy.
    pub(crate) fn pause_cpu(&mut self) {
        for slot in self.cpu.values_mut() {
            slot.above_since = None;
        }
    }

    /// Fold one write-rate reading in; returns true when the process is hot
    /// (>= 2 MB/s in >= 3 of the last 5 samples).
    pub(crate) fn add_write(&mut self, key: ProcessKey, bytes: u64, gap: f32) -> bool {
        let fast = gap > 0.0 && bytes as f32 / gap >= 2_000_000.0;
        let ring = self.writes.entry(key).or_default();
        ring.push_back(fast);
        while ring.len() > 5 {
            ring.pop_front();
        }
        ring.iter().filter(|fast| **fast).count() >= 3
    }

    /// Hot right now, without a new reading.
    pub(crate) fn hot(&self, key: ProcessKey) -> bool {
        let nudged = self.nudged.get(&key).is_some_and(|at| {
            SystemTime::now()
                .duration_since(*at)
                .is_ok_and(|age| age < NUDGE_WINDOW)
        });
        nudged
            || self
                .writes
                .get(&key)
                .is_some_and(|ring| ring.iter().filter(|fast| **fast).count() >= 3)
    }

    /// Forget processes that are gone and old secret touches.
    pub(crate) fn retain_live(&mut self, live: &dyn Fn(&ProcessKey) -> bool, now: SystemTime) {
        self.cpu.retain(|key, _| live(key));
        self.writes.retain(|key, _| live(key));
        self.nudged.retain(|key, _| live(key));
        self.secrets.retain(|_, at| {
            now.duration_since(*at)
                .is_ok_and(|age| age <= SECRET_WINDOW)
        });
    }
}
