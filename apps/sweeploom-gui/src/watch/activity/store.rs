//! `app_data/watch-w2.json` (A.11 of the spec): settings, baselines, snoozes, first sightings,
//! Wi-Fi networks and alert facts. Capped, no secrets, written atomically off the UI thread.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::super::types::AlertId;
use super::super::wifi::facts::FactsFile;
use super::super::wifi::nets::Nets;
use super::Settings;
use super::baseline::ActorBase;

/// File format version.
pub(super) const VERSION: u32 = 1;
/// File name under app data.
pub(super) const NAME: &str = "watch-w2.json";
/// Baselines kept.
pub(super) const MAX_BASELINES: usize = 300;
/// Alert facts kept.
pub(super) const MAX_FACTS: usize = 64;
/// The file never grows past this.
pub(super) const MAX_BYTES: usize = 512 * 1024;
/// Saves at most this often.
const DEBOUNCE: Duration = Duration::from_secs(60);
/// The Rules note after a bad file.
pub(super) const BAD_NOTE: &str = "The Watch 2 state file could not be read; it was kept as watch-w2.json.bad and learning starts over";

/// The file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct FileV1 {
    pub version: u32,
    pub settings: Settings,
    pub baselines: BTreeMap<String, ActorBase>,
    pub snoozes: BTreeMap<String, u64>,
    pub usb_seen: BTreeMap<String, u64>,
    pub wifi: Nets,
    pub facts: BTreeMap<String, FactsFile>,
}

/// Read the file. A corrupt or newer file is renamed `.bad`, and the state starts empty.
pub(super) fn load(path: &Path) -> (FileV1, Option<&'static str>) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return (FileV1::default(), None),
    };
    match serde_json::from_slice::<FileV1>(&bytes) {
        Ok(file) if file.version <= VERSION => (file, None),
        _ => {
            let _ = std::fs::rename(path, path.with_extension("json.bad"));
            (FileV1::default(), Some(BAD_NOTE))
        }
    }
}

fn cap_map<V>(map: &mut BTreeMap<String, V>, cap: usize, at: impl Fn(&V) -> u64) {
    if map.len() <= cap {
        return;
    }
    let mut times: Vec<u64> = map.values().map(&at).collect();
    times.sort_unstable();
    let cut = times[map.len() - cap];
    map.retain(|_, v| at(v) >= cut);
    while map.len() > cap {
        let Some(key) = map.keys().next().cloned() else {
            break;
        };
        map.remove(&key);
    }
}

/// Apply the caps and serialize; the oldest baselines go until the file fits.
pub(super) fn encode(file: &mut FileV1) -> Vec<u8> {
    file.version = VERSION;
    cap_map(&mut file.baselines, MAX_BASELINES, |b| b.seen_ms);
    cap_map(&mut file.usb_seen, super::usb::MAX_SEEN, |at| *at);
    cap_map(&mut file.facts, MAX_FACTS, |f| f.at_ms);
    file.wifi.cap();
    loop {
        let bytes = serde_json::to_vec(file).unwrap_or_default();
        if bytes.len() <= MAX_BYTES || file.baselines.is_empty() {
            return bytes;
        }
        let keep = file.baselines.len() * 3 / 4;
        cap_map(&mut file.baselines, keep, |b| b.seen_ms);
    }
}

/// Write `bytes` next to `path`, then rename over it.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Debounced saving.
#[derive(Debug)]
pub(super) struct Saver {
    path: Option<PathBuf>,
    /// Something changed since the last save.
    pub dirty: bool,
    last: Option<SystemTime>,
    busy: Option<std::thread::JoinHandle<()>>,
}

impl Saver {
    /// Save to `dir/watch-w2.json`; `None`: never.
    pub(super) fn new(dir: Option<&Path>) -> Self {
        Self {
            path: dir.map(|dir| dir.join(NAME)),
            dirty: false,
            last: None,
            busy: None,
        }
    }

    /// The file path.
    pub(super) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// A save is due: dirty, and the last one was a minute ago.
    pub(super) fn due(&self, now: SystemTime) -> bool {
        self.path.is_some()
            && self.dirty
            && self
                .busy
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished)
            && self
                .last
                .is_none_or(|at| now.duration_since(at).is_ok_and(|gap| gap >= DEBOUNCE))
    }

    /// Write on a "sweeploom-watch-w2-save" thread.
    pub(super) fn save_async(&mut self, bytes: Vec<u8>, now: SystemTime) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.dirty = false;
        self.last = Some(now);
        self.busy = std::thread::Builder::new()
            .name("sweeploom-watch-w2-save".to_owned())
            .spawn(move || {
                let _ = write_atomic(&path, &bytes);
            })
            .ok();
    }

    /// Write now (exit, background).
    pub(super) fn save_now(&mut self, bytes: &[u8]) {
        if let Some(busy) = self.busy.take() {
            let _ = busy.join();
        }
        if let Some(path) = &self.path {
            let _ = write_atomic(path, bytes);
        }
        self.dirty = false;
    }
}

impl super::Activity {
    /// Take in what the file held.
    pub(super) fn load(&mut self, file: FileV1) {
        self.settings = file.settings;
        self.brain.bases.map = file.baselines.into_iter().collect();
        self.snoozes = file.snoozes.into_iter().collect();
        self.usb.seen = file.usb_seen.into_iter().collect();
        if self.app_data.is_some() {
            *super::super::wifi::nets::shared()
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = file.wifi;
        }
        for (key, facts) in file.facts {
            if let Ok(id) = u64::from_str_radix(&key, 16) {
                self.facts.insert(AlertId(id), facts.to_facts());
            }
        }
    }

    /// What goes into the file.
    pub(super) fn to_file(&self) -> FileV1 {
        let now = super::super::memory::ms(self.last_now);
        let wifi = if self.app_data.is_some() {
            super::super::wifi::nets::shared()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        } else {
            Nets::default()
        };
        FileV1 {
            version: VERSION,
            settings: self.settings.clone(),
            baselines: (self.brain.bases.map.iter())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            snoozes: (self.snoozes.iter())
                .filter(|(_, until)| **until > now)
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            usb_seen: self.usb.seen.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            wifi,
            facts: (self.facts.iter())
                .map(|(id, facts)| (format!("{:016x}", id.0), FactsFile::from_facts(facts)))
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "tests_store.rs"]
mod tests;
