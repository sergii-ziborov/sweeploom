//! The engine behind [`Watch`]: per-sample rules, file batches, persistence
//! checks and saving. Rule evaluation does no file-system calls.

use std::collections::{HashSet, VecDeque};
use std::net::SocketAddr;
use std::time::{Duration, Instant, SystemTime};

use sweeploom_core::ProcessKey;
use sweeploom_network::NameSource;
use sweeploom_platform::UserLocations;
use sweeploom_process::ProcessSnapshotSet;

use super::activity::Activity;
use super::book::Book;
use super::connlog::ConnectLog;
use super::files_job::{Files, Runner};
use super::finding::Finding;
use super::memory::Memory;
use super::persist::{Baselines, Reading};
use super::places::Places;
use super::procs::Procs;
use super::rules::{Ctx, public_remote};
use super::rules_file::DocWrites;
use super::store::Store;
use super::types::AlertId;
use super::ui_state::UiState;
use super::wifi::{Source, WifiWatch};
use super::{SampleInfo, WatchView};
use crate::netview::FlowHistory;

#[path = "engine_hooks.rs"]
mod hooks;
#[path = "engine_sample.rs"]
mod sample;
#[path = "engine_store.rs"]
mod store_io;
#[path = "engine_tick.rs"]
mod tick;

/// Rules that mark an actor as having touched a secret. Attribution to an
/// agent session never lowers them.
pub(crate) const SECRET_RULES: &[&str] = &[
    "file.browser_secrets",
    "file.ssh_keys",
    "file.cloud_creds",
    "file.password_db",
    "file.wallet",
    "file.install_script",
];
/// New or reopened ids kept for the toast and the tray.
const FRESH_MAX: usize = 32;

/// The engine and its state.
pub(crate) struct Watch {
    pub(super) inert: bool,
    pub(super) view: WatchView,
    pub(super) selected: Option<AlertId>,
    pub(super) ui: UiState,
    /// Shot fixtures replaced the alerts: real findings do not mix in.
    pub(super) fake: bool,
    pub(super) book: Book,
    pub(super) places: Places,
    pub(super) mem: Memory,
    /// Activity spikes, early warning and removable drives (Watch 2).
    pub(super) activity: Activity,
    /// The Wi-Fi listener and its judge (Watch 2).
    wifi: WifiWatch,
    log: ConnectLog,
    files: Files,
    docs: DocWrites,
    procs: Procs,
    /// Findings waiting for a signature check before they are attributed.
    held: super::origin::Held,
    public: HashSet<ProcessKey>,
    baselines: Baselines,
    checks: tick::Checks,
    store: Option<Store>,
    last_at: Option<SystemTime>,
    gaps: VecDeque<(SystemTime, f32)>,
    pub(super) last_light: Option<Instant>,
    self_pid: u32,
    names: fn(&SocketAddr) -> NameSource,
    /// Alerts that are new or reopened since the UI last took them.
    pub(super) fresh: Vec<AlertId>,
    /// A load problem, for the Rules note.
    pub(super) note: Option<&'static str>,
    /// Stored entries dropped because their rule id is unknown.
    pub(super) dropped: usize,
    dirty: bool,
    saved_seen: usize,
    enabled: bool,
    pub(super) tray_shown: Option<usize>,
}

impl Watch {
    fn build(places: Places, runner: Runner, inline: bool, reader: fn() -> Reading) -> Self {
        Self {
            inert: false,
            view: WatchView::default(),
            selected: None,
            ui: UiState::default(),
            fake: false,
            book: Book::default(),
            places,
            mem: Memory::default(),
            activity: Activity::new(None),
            wifi: WifiWatch::new(Source::None),
            log: ConnectLog::default(),
            files: Files::new(runner, inline),
            docs: DocWrites::default(),
            procs: Procs::default(),
            held: super::origin::Held::default(),
            public: HashSet::new(),
            baselines: Baselines::default(),
            checks: tick::Checks::new(reader, inline),
            store: None,
            last_at: None,
            gaps: VecDeque::new(),
            last_light: None,
            self_pid: std::process::id(),
            names: crate::netview::name_source,
            fresh: Vec::new(),
            note: None,
            dropped: 0,
            dirty: false,
            saved_seen: 0,
            enabled: true,
            tray_shown: None,
        }
    }

    /// Load `watch.json`. The App Store edition is inert.
    pub(crate) fn new(locations: &UserLocations) -> Self {
        if crate::edition::STORE {
            return Self::inert();
        }
        let path = locations.app_data.join("watch.json");
        let (mut file, note) = super::store::load(&path);
        let mut watch = Self::build(
            Places::current(locations),
            sweeploom_procio::open_files_many,
            false,
            super::persist::read::current,
        );
        watch.load_file(&mut file);
        watch.activity = Activity::new(Some(&locations.app_data));
        watch.wifi = WifiWatch::new(Source::Os);
        // A file that is held cannot be loaded: never replace it with an empty state.
        if note != Some(super::store::LOCKED_NOTE) {
            watch.store = Some(Store::new(path));
        }
        watch.note = note;
        watch
    }

    /// No evaluation, no files, no persistence: tests and the App Store edition.
    pub(crate) fn inert() -> Self {
        let mut watch = Self::build(Places::default(), |_, _, _| {}, true, Reading::default);
        watch.inert = true;
        watch
    }

    /// True for the App Store edition and plain test apps.
    pub(crate) fn is_inert(&self) -> bool {
        self.inert
    }

    /// When the last light sample was taken.
    pub(crate) fn last_light(&self) -> Option<Instant> {
        self.last_light
    }

    /// Note that a light sample was just taken.
    pub(crate) fn note_light(&mut self, now: Instant) {
        self.last_light = Some(now);
    }

    fn fold(&mut self, finding: Finding, now: SystemTime) {
        if SECRET_RULES.contains(&finding.rule) {
            self.mem.secrets.insert(finding.actor_key.clone(), now);
        }
        if let Some(id) = self.book.fold(finding, now) {
            self.fresh.retain(|known| *known != id);
            self.fresh.push(id);
            if self.fresh.len() > FRESH_MAX {
                self.fresh.remove(0);
            }
        }
    }

    /// Feed one sample to the rules. No file-system calls.
    pub(crate) fn on_sample(
        &mut self,
        snapshot: &ProcessSnapshotSet,
        flows: &FlowHistory,
        now: SystemTime,
        info: SampleInfo,
    ) {
        if self.inert || !self.enabled || self.fake {
            return;
        }
        let (gap, max_gap) = self.gaps(now, info);
        let procs = Procs::build(
            &snapshot.processes,
            &self.places,
            &mut self.mem,
            self.self_pid,
            now,
        );
        self.track(&snapshot.processes, &procs, now);
        if info.kind == super::SampleKind::Background {
            self.mem.pause_cpu();
        } else {
            for proc in &procs.list {
                self.mem.add_cpu(proc.key, proc.cpu, gap, now);
                self.mem.add_write(proc.key, proc.write_delta, gap);
            }
        }
        self.mem.retain_live(&|key| procs.get(*key).is_some(), now);
        let changed = self.log.record(flows, &procs, gap, now);
        let recent = |at: SystemTime| {
            now.duration_since(at)
                .map_or(true, |age| age <= Duration::from_secs(300))
        };
        self.public = flows
            .iter()
            .filter(|record| public_remote(record).is_some() && recent(record.last_seen))
            .map(|record| record.key.owner)
            .collect();
        let mut findings = super::rules::run(&Ctx {
            now,
            info,
            gap,
            max_gap,
            procs: &procs,
            flows,
            places: &self.places,
            mem: &self.mem,
            log: &self.log,
            changed: &changed,
            names: self.names,
            book: &self.book,
            off: &self.book.disabled,
        });
        findings.extend(self.run_activity(snapshot, &procs, &changed, (now, info, gap)));
        let now_ms = super::memory::ms(now);
        let held = &mut self.held;
        super::origin::attribute(&mut findings, held, &self.places, &self.mem, now_ms);
        for finding in findings {
            self.fold(finding, now);
        }
        self.book.trim();
        self.book.tidy(now, &|key| procs.get(*key).is_some());
        self.procs = procs;
        self.last_at = Some(now);
    }

    /// Write pending state now.
    pub(crate) fn flush(&mut self) {
        if self.inert || self.fake {
            return;
        }
        self.activity.flush();
        let file = self.to_file();
        if let Some(store) = &mut self.store {
            store.save_now(&file);
            self.book.dirty = false;
            self.dirty = false;
            self.saved_seen = self.mem.exe_seen.len();
        }
    }

    /// Forget first sightings and baselines (Clear alert history).
    pub(super) fn clear_memory(&mut self) {
        self.mem.exe_seen.clear();
        self.mem.products.clear();
        self.baselines = Baselines::default();
        self.activity.clear();
        self.held = super::origin::Held::default();
        self.dirty = true;
    }

    /// `(listed, not covered)` in the last file batch.
    pub(super) fn files_coverage(&self) -> (usize, usize) {
        self.files.coverage
    }

    /// Follow the Watch setting: when off, nothing is evaluated or sampled.
    pub(crate) fn sync_prefs(&mut self, prefs: &crate::prefs::Prefs) {
        self.enabled = prefs.watch_live;
        let on = self.enabled && !crate::edition::STORE;
        self.wifi
            .set_enabled(on, None, self.activity.settings().wifi_options());
    }
}
