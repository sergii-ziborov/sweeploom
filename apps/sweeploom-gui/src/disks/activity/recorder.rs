//! The disk recorder: reads the counters on its own thread, turns them into points and folds them into
//! each disk's minute and hour rings.
//!
//! [`Core`] is the whole logic and has no thread, clock or window in it, so the tests drive it step by
//! step; [`Handle`] wraps it in the thread `sweeploom-disk-activity`, which sleeps in `Gate::wait`
//! (1 s while Activity is open, a minute in the background, not at all when paused) and shares its
//! rings with the screen through `Arc<Mutex<Shared>>`.

use std::time::{SystemTime, UNIX_EPOCH};

use sweeploom_disks::activity::{CounterSource, Counters, Device};
use sweeploom_disks::{DiskBackend, DiskError, DiskSnapshot};

use super::series::Rings;
use super::slot::Slot;
use super::store::Store;

/// Identity (the disk list and who is who) is read this often.
const IDENTITY_EVERY: u32 = 600;
/// Temperature is read this often.
const HEALTH_EVERY: u32 = 300;
/// Rings are written this often, when they changed.
const SAVE_EVERY: u32 = 600;
/// All counters at zero for this long on Windows means the counters are switched off.
const OFF_AFTER: u32 = 10;

/// What the recorder is doing, for the empty states of the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// Reading.
    Running,
    /// The counter source lists no disk.
    Unavailable,
    /// Windows has the disk counters switched off (`diskperf -y` turns them on).
    Off,
    /// The reader stopped; the text says why.
    Failed(String),
}

/// The recorder's logic.
pub(super) struct Core {
    source: Box<dyn CounterSource>,
    backend: Option<Box<dyn DiskBackend>>,
    store: Store,
    slots: Vec<Slot>,
    state: State,
    watch_off: bool,
    zero_since: Option<u32>,
    last_identity: Option<u32>,
    last_health: Option<u32>,
    last_save: Option<u32>,
    /// Files written so far (tests count them to see that unchanged rings are not rewritten).
    pub(super) writes: usize,
}

impl Core {
    /// `watch_off`: look for the Windows "counters are off" state.
    pub(super) fn new(
        source: Box<dyn CounterSource>,
        backend: Option<Box<dyn DiskBackend>>,
        store: Store,
        watch_off: bool,
    ) -> Self {
        Self {
            source,
            backend,
            store,
            slots: Vec::new(),
            state: State::Running,
            watch_off,
            zero_since: None,
            last_identity: None,
            last_health: None,
            last_save: None,
            writes: 0,
        }
    }

    /// The rings, as the screen draws them.
    pub(super) fn series(&self) -> Vec<Rings> {
        self.slots
            .iter()
            .map(|s| Rings::from_tiered(s.key.clone(), s.info.clone(), &s.tiered))
            .collect()
    }

    pub(super) fn state(&self) -> &State {
        &self.state
    }

    pub(super) fn memory_only(&self) -> bool {
        self.store.is_memory_only()
    }

    /// Give the next step a fresh look at the disks and their identities.
    pub(super) fn forget_identity(&mut self) {
        self.last_identity = None;
    }

    /// One reading at unix time `now`.
    pub(super) fn step(&mut self, now: u32) {
        if due(self.last_identity, now, IDENTITY_EVERY) {
            self.last_identity = Some(now);
            self.refresh_identity();
        }
        if due(self.last_health, now, HEALTH_EVERY) {
            self.last_health = Some(now);
            self.read_health();
        }
        let reads = self.source.read();
        let zero = reads.iter().all(|(_, r)| r.as_ref().is_ok_and(all_zero));
        self.judge(&reads);
        for (local, result) in reads {
            if let Some(slot) = self.slots.iter_mut().find(|s| s.local == local) {
                slot.record(result, now);
            }
        }
        self.check_off(zero, now);
        if due(self.last_save, now, SAVE_EVERY) {
            self.last_save = Some(now);
            self.save();
        }
    }

    /// Write every ring that changed since the last write.
    pub(super) fn save(&mut self) {
        for slot in self.slots.iter_mut().filter(|s| s.dirty) {
            if self.store.save_disk(&slot.key, &slot.tiered).is_ok() {
                slot.dirty = false;
                if !self.store.is_memory_only() {
                    self.writes += 2;
                }
            }
        }
    }

    /// Every read failed: say why. A read that works again clears it.
    fn judge(&mut self, reads: &[(String, Result<Counters, DiskError>)]) {
        let failure = reads.iter().find_map(|(_, r)| r.as_ref().err());
        match failure {
            Some(error) if reads.iter().all(|(_, r)| r.is_err()) => {
                self.state = State::Failed(error.to_string());
            }
            _ if matches!(self.state, State::Failed(_)) => self.state = State::Running,
            _ => {}
        }
    }

    fn check_off(&mut self, zero: bool, now: u32) {
        if !self.watch_off || self.slots.is_empty() {
            return;
        }
        if !zero {
            self.zero_since = None;
            if self.state == State::Off {
                self.state = State::Running;
            }
        } else if let Some(since) = self.zero_since {
            if now.saturating_sub(since) >= OFF_AFTER {
                self.state = State::Off;
            }
        } else {
            self.zero_since = Some(now);
        }
    }

    fn refresh_identity(&mut self) {
        let devices = self.source.devices();
        let snapshot = self.backend.as_ref().and_then(|b| b.snapshot().ok());
        if devices.is_empty() && self.slots.is_empty() {
            self.state = State::Unavailable;
        } else if self.state == State::Unavailable {
            self.state = State::Running;
        }
        for device in devices {
            self.place(&device, snapshot.as_ref());
        }
    }

    /// Find or make the slot of `device`, under the key the snapshot gives it.
    fn place(&mut self, device: &Device, snapshot: Option<&DiskSnapshot>) {
        let disk =
            snapshot.and_then(|s| s.disks.iter().find(|d| device.number == Some(d.id.number)));
        let key = disk.map_or_else(
            || format!("local:{}", device.local),
            |d| d.id.unique.clone(),
        );
        let index = match self.slots.iter().position(|s| s.local == device.local) {
            Some(index) => index,
            None => {
                self.slots
                    .push(Slot::new(device, &key, self.store.load_disk(&key)));
                self.slots.len() - 1
            }
        };
        if self.slots[index].key != key {
            self.rekey(index, key);
        }
        let slot = &mut self.slots[index];
        slot.id = disk.map(|d| d.id.clone());
        slot.info.number = device.number;
        slot.info.member = disk.is_some_and(|d| d.managed.is_some());
    }

    /// The disk's identity arrived (or changed): its ring moves to the new key. A ring already stored
    /// under the new key wins, and the few points held under the old one are dropped.
    fn rekey(&mut self, index: usize, key: String) {
        let stored = self.store.load_disk(&key);
        let slot = &mut self.slots[index];
        if !stored.minute.is_empty() || !stored.hour.is_empty() {
            slot.tiered = stored;
        }
        self.store.remove_disk(&slot.key);
        slot.key = key;
        slot.dirty = true;
    }

    fn read_health(&mut self) {
        let Some(backend) = &self.backend else { return };
        for slot in &mut self.slots {
            let Some(health) = slot.id.as_ref().and_then(|id| backend.health(id).ok()) else {
                continue;
            };
            slot.temp = health.temperature_c;
            slot.info.warn_c = health.temperature_warn_c;
            slot.info.crit_c = health.temperature_crit_c;
        }
    }
}

fn all_zero(c: &Counters) -> bool {
    c.read_bytes == 0 && c.write_bytes == 0 && c.reads == 0 && c.writes == 0
}

fn due(last: Option<u32>, now: u32, every: u32) -> bool {
    last.is_none_or(|at| now.saturating_sub(at) >= every || now < at)
}

/// Unix seconds now.
pub(super) fn unix_now() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    u32::try_from(secs).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "recorder_files_tests.rs"]
mod files_tests;
#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
