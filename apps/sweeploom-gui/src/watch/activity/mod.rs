//! Activity spikes, early warning and removable drives (Watch 2; contract W2-0, bodies W2).
//!
//! Points are built only from `Full` and `WatchOnly` samples, and the per-sample work does no
//! file-system calls: drive facts and signatures come from their own thread, and the state file
//! is written off the UI thread (except `flush` at exit).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use super::book::Book;
use super::connlog::{ConnectLog, LogKey};
use super::finding::Finding;
use super::memory::Memory;
use super::places::Places;
use super::procs::Procs;
use super::types::AlertId;
use super::wifi::WifiFacts;
use super::{SampleInfo, SampleKind};

mod acc;
mod baseline;
#[cfg(test)]
#[path = "bench.rs"]
mod bench;
mod detect;
mod drives;
mod files;
mod judge;
mod series;
mod settings;
mod shapes;
mod store;
mod usb;
mod words;

pub(crate) use series::{Cmd, shown, value};
pub(crate) use settings::{Floors, Metric, Sensitivity, Settings};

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
    /// Contract field; the activity rules read nudges through `nudges()` instead.
    #[allow(dead_code)]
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

/// The activity engine.
pub(crate) struct Activity {
    settings: Settings,
    app_data: Option<PathBuf>,
    nudged: Vec<ProcessKey>,
    facts: HashMap<AlertId, WifiFacts>,
    charts: HashMap<AlertId, (String, Metric)>,
    acc: acc::Acc,
    net: acc::NetDeltas,
    brain: judge::Brain,
    seen: files::Seen,
    usb: usb::Usb,
    drives: drives::Drives,
    snoozes: HashMap<String, u64>,
    saver: store::Saver,
    note: Option<&'static str>,
    offset: fn(SystemTime) -> i64,
    actors: HashMap<ProcessKey, String>,
    last_now: SystemTime,
    cadence: f32,
}

impl Activity {
    /// `None`: tests and the inert engine (no file is read or written).
    pub(crate) fn new(app_data: Option<&Path>) -> Self {
        let real = app_data.is_some();
        let probe: Arc<dyn drives::Probe> = if real {
            Arc::new(drives::OsProbe)
        } else {
            Arc::new(drives::NoProbe)
        };
        let mut activity = Self {
            settings: Settings::default(),
            app_data: app_data.map(Path::to_path_buf),
            nudged: Vec::new(),
            facts: HashMap::new(),
            charts: HashMap::new(),
            acc: acc::Acc::default(),
            net: acc::NetDeltas::default(),
            brain: judge::Brain::default(),
            seen: files::Seen::default(),
            usb: usb::Usb::default(),
            drives: drives::Drives::new(probe, !real),
            snoozes: HashMap::new(),
            saver: store::Saver::new(app_data),
            note: None,
            offset: if real {
                sweeploom_network::local_utc_offset_secs
            } else {
                |_| 0
            },
            actors: HashMap::new(),
            last_now: SystemTime::UNIX_EPOCH,
            cadence: 0.0,
        };
        if let Some(path) = activity.saver.path().map(Path::to_path_buf) {
            let (file, note) = store::load(&path);
            activity.note = note;
            activity.load(file);
            activity.sync_facts();
        }
        activity
    }

    /// Judge one sample. Returns findings (spike, trend, usb) to fold into the book.
    pub(crate) fn on_sample(&mut self, view: &SampleView<'_>) -> Vec<Finding> {
        self.facts.retain(|id, _| view.book.get(*id).is_some());
        self.charts.retain(|id, _| view.book.get(*id).is_some());
        let argv: HashMap<ProcessKey, &[String]> = (view.snapshot.processes.iter())
            .map(|p| (p.key, p.command.as_slice()))
            .collect();
        let look = usb::Look {
            now: view.now,
            procs: view.procs,
            places: view.places,
            argv: &argv,
        };
        // First sightings run in the tray too; a gap is long against the slower of two cadences.
        let mut out = self.usb.sample(&look, &mut self.drives);
        if view.off.contains("app.usb_exec") {
            out.clear();
        }
        let cadence = view.info.cadence.as_secs_f32();
        let nominal = cadence.max(self.cadence).max(1.0);
        self.cadence = cadence;
        if view.info.kind == SampleKind::Background {
            self.acc.break_point();
            return out;
        }
        self.last_now = view.now;
        self.actors = (view.procs.list.iter())
            .map(|p| (p.key, p.actor_key.clone()))
            .collect();
        let inputs = acc::inputs(view, &mut self.net);
        if view.gap > 3.0 * nominal {
            self.acc.break_point();
            return out;
        }
        let Some(closed) = self.acc.add(view.now, view.gap, inputs) else {
            return out;
        };
        self.seen.prune(view.now);
        let offset = (self.offset)(view.now);
        let ctx = judge::Ctx {
            now: view.now,
            procs: view.procs,
            places: view.places,
            book: view.book,
            off: view.off,
            settings: &self.settings,
            slot: baseline::slot(closed.start, offset),
            seen: &self.seen,
            drives: &self.drives,
            snoozes: &self.snoozes,
            offset,
            gap: view.gap,
            argv: &argv,
        };
        let found = self.brain.point(&closed, &ctx);
        self.nudged.append(&mut self.brain.nudges);
        self.chart(&found);
        out.extend(found);
        self.saver.dirty = true;
        out
    }

    /// Drive classification job, the card's commands and the debounced save. `true` asks for a
    /// repaint.
    pub(crate) fn tick(&mut self, now: SystemTime, places: &mut Places) -> bool {
        let commands = self.run_commands(now);
        crate::watch::wifi::set_limits(self.settings.wifi_drops, self.settings.wifi_pmf_note);
        let changed = self.drives.tick(now);
        let removable = self.drives.removable();
        let differs = places.removable != removable;
        if differs {
            places.removable = removable;
        }
        if self.saver.due(now) {
            self.brain.bases.cap(store::MAX_BASELINES);
            let bytes = store::encode(&mut self.to_file());
            self.saver.save_async(bytes, now);
        }
        changed || differs || commands
    }

    /// Apps to put in the hot file-batch set, once each.
    pub(crate) fn nudges(&mut self) -> Vec<ProcessKey> {
        std::mem::take(&mut self.nudged)
    }

    /// Write pending state now.
    pub(crate) fn flush(&mut self) {
        if self.saver.path().is_some() && self.saver.dirty {
            let bytes = store::encode(&mut self.to_file());
            self.saver.save_now(&bytes);
        }
    }

    /// Clear alert history: baselines, first sightings and Wi-Fi networks. Keeps settings and snoozes.
    pub(crate) fn clear(&mut self) {
        self.facts.clear();
        self.charts.clear();
        self.brain = judge::Brain::default();
        self.usb.clear();
        self.seen.clear();
        series::clear_shown();
        if self.app_data.is_some() {
            let mut nets = super::wifi::nets::shared()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            nets.nets.clear();
        }
        self.saver.dirty = true;
    }

    /// The settings, for the Rules tab.
    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        self.saver.dirty = true;
        &mut self.settings
    }

    /// The chart data of one app and metric.
    pub(crate) fn series(&self, actor_key: &str, metric: Metric) -> Option<Series> {
        let slot = baseline::slot(self.last_now, (self.offset)(self.last_now));
        let b = &self.brain;
        series::series(&b.hist, &b.bases, &self.settings, actor_key, metric, slot)
    }

    /// A line for the Rules status: "Skipped a burst across 12 apps at 14:03".
    pub(crate) fn status_line(&self) -> Option<String> {
        self.brain
            .status
            .clone()
            .or_else(|| self.note.map(str::to_owned))
    }
}

/// What a batch of open files says: counts and removable roots, never names.
pub(crate) fn extra(items: &[sweeploom_procio::OpenFile], places: &Places) -> Touched {
    files::extra(items, places)
}

#[cfg(test)]
#[path = "tests_contract.rs"]
mod tests;
