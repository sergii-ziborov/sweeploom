//! Activity spikes, early warning and removable drives (Watch 2). Frozen contract (W2-0). Package
//! W2 fills in the bodies; the signatures below do not change.
//!
//! **Stub.** Nothing is judged, nothing is stored and no thread starts until W2 lands. Points are
//! built only from `Full` and `WatchOnly` samples, and the per-sample work does no file-system calls.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use super::SampleInfo;
use super::book::Book;
use super::connlog::{ConnectLog, LogKey};
use super::finding::Finding;
use super::memory::Memory;
use super::places::Places;
use super::procs::Procs;
use super::types::AlertId;
use super::wifi::WifiFacts;

mod settings;

#[allow(unused_imports)] // Floors and Sensitivity are used by the Rules settings (package W2).
pub(crate) use settings::{Floors, Sensitivity, Settings};

/// What is measured per app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Metric {
    /// CPU, percent of one core.
    Cpu,
    /// Disk read, MB/s (on Windows this counts all I/O of the process).
    Read,
    /// Disk write, MB/s.
    Write,
    /// Upload, MB/s (needs byte counts).
    Up,
    /// Download, MB/s (needs byte counts).
    Down,
    /// New connections per minute.
    Conns,
    /// New child processes per minute.
    Kids,
}

impl Metric {
    /// All seven, in table order.
    pub(crate) const ALL: [Self; 7] = [
        Self::Cpu,
        Self::Read,
        Self::Write,
        Self::Up,
        Self::Down,
        Self::Conns,
        Self::Kids,
    ];

    /// The id used in the store and in alert targets.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Read => "read",
            Self::Write => "write",
            Self::Up => "up",
            Self::Down => "down",
            Self::Conns => "conns",
            Self::Kids => "kids",
        }
    }

    /// Word for titles: "write jumped to ...".
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Read => "disk read",
            Self::Write => "write",
            Self::Up => "upload",
            Self::Down => "download",
            Self::Conns => "new connections",
            Self::Kids => "new child processes",
        }
    }
}

/// One sample, as the activity rules see it.
pub(crate) struct SampleView<'a> {
    /// When it was taken.
    pub now: SystemTime,
    /// Where it came from.
    pub info: SampleInfo,
    /// Seconds since the previous sample.
    pub gap: f32,
    /// The processes, with identity and places worked out.
    pub snapshot: &'a ProcessSnapshotSet,
    /// The same, as the rules see them.
    pub procs: &'a Procs,
    /// New connections.
    pub log: &'a ConnectLog,
    /// Connection keys that changed in this sample.
    pub changed: &'a [LogKey],
    /// Known folders.
    pub places: &'a Places,
    /// What Watch remembers.
    pub mem: &'a Memory,
    /// The alert book (for coordination with `file.mass_write`).
    pub book: &'a Book,
    /// Rules the user switched off.
    pub off: &'a HashSet<&'static str>,
}

/// What one batch of open files said about one app: counts and mount roots, never file names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Touched {
    /// Distinct document-folder files open for reading.
    pub docs_read: u16,
    /// Distinct document-folder files open for writing.
    pub docs_write: u16,
    /// Mount roots of removable volumes with the number of files open on each (at most 4).
    pub removable: Vec<(String, u16)>,
}

/// The last 30 minutes of one metric of one app, for the chart.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Series {
    /// `(unix seconds, rate)` of the 30-second points.
    pub points: Vec<(f64, f32)>,
    /// The app's typical rate in this time of day.
    pub typical: f32,
    /// The usual band `(low, high)`.
    pub band: (f32, f32),
    /// The rate that would be a spike.
    pub line: f32,
}

/// The activity engine. State is private; W2 fills it.
pub(crate) struct Activity {
    settings: Settings,
    app_data: Option<PathBuf>,
    nudged: Vec<ProcessKey>,
    facts: HashMap<AlertId, WifiFacts>,
}

impl Activity {
    /// `None`: tests and the inert engine (no file is read or written).
    pub(crate) fn new(app_data: Option<&Path>) -> Self {
        Self {
            settings: Settings::default(),
            app_data: app_data.map(Path::to_path_buf),
            nudged: Vec::new(),
            facts: HashMap::new(),
        }
    }

    /// Judge one sample. Returns findings (spike, trend, usb) to fold into the book.
    pub(crate) fn on_sample(&mut self, view: &SampleView<'_>) -> Vec<Finding> {
        let _ = view;
        Vec::new()
    }

    /// What the last file batch saw per app.
    pub(crate) fn on_files(&mut self, extra: &[(ProcessKey, Touched)], now: SystemTime) {
        let _ = (extra, now);
    }

    /// Drive classification job and debounced save. `true` asks for a repaint.
    pub(crate) fn tick(&mut self, now: SystemTime, places: &mut Places) -> bool {
        let _ = (now, places);
        false
    }

    /// Apps to put in the hot file-batch set, once each.
    pub(crate) fn nudges(&mut self) -> Vec<ProcessKey> {
        std::mem::take(&mut self.nudged)
    }

    /// Write pending state now.
    pub(crate) fn flush(&mut self) {}

    /// Clear alert history: baselines, first sightings and Wi-Fi networks. Keeps settings and snoozes.
    pub(crate) fn clear(&mut self) {
        self.facts.clear();
    }

    /// The settings, for the Rules tab.
    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// The settings.
    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The chart data of one app and metric.
    pub(crate) fn series(&self, actor_key: &str, metric: Metric) -> Option<Series> {
        let _ = (actor_key, metric);
        None
    }

    /// A line for the Rules status: "Skipped a burst across 12 apps at 14:03".
    pub(crate) fn status_line(&self) -> Option<String> {
        None
    }

    /// Keep the Wi-Fi facts of an alert (dropped with the alert).
    pub(crate) fn keep_facts(&mut self, id: AlertId, facts: WifiFacts) {
        self.facts.insert(id, facts);
    }

    /// The Wi-Fi facts of an alert.
    pub(crate) fn facts(&self, id: AlertId) -> Option<&WifiFacts> {
        self.facts.get(&id)
    }
}

/// What a batch of open files says: counts and removable roots. The stub finds nothing.
pub(crate) fn extra(items: &[sweeploom_procio::OpenFile], places: &Places) -> Touched {
    let _ = (items, places);
    Touched::default()
}

#[cfg(test)]
#[path = "tests_contract.rs"]
mod tests;
