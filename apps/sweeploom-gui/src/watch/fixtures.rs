//! Test fixtures: processes, flows and a bench that feeds samples at a real
//! cadence, under the demo profile `C:\Users\demo`.
// Clippy 1.97 flags the `const { .. }` thread-local form too (a false positive).
#![allow(clippy::missing_const_for_thread_local)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::{
    NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot,
};
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_procio::{Limits, Listing, OpenFile, OpenKind};

use super::persist::Reading;
use super::types::{Alert, Severity};
use super::{SampleInfo, SampleKind, TickGate, Watch};
use crate::netview::FlowHistory;

/// Seconds after this are the fixture clock.
pub(crate) const BASE: u64 = 1_800_000_000;

/// Fixture time.
pub(crate) fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(BASE + secs)
}

/// A demo-profile path: `~` is `C:\Users\demo`, `%L%` is Local, `%R%` is Roaming.
pub(crate) fn demo(path: &str) -> String {
    path.replace('~', r"C:\Users\demo")
        .replace("%L%", r"C:\Users\demo\AppData\Local")
        .replace("%R%", r"C:\Users\demo\AppData\Roaming")
}

/// A process started an hour before the fixture clock.
pub(crate) fn proc(pid: u32, name: &str, exe: Option<&str>) -> ProcessSnapshot {
    let started = at(0) - Duration::from_secs(3600 + u64::from(pid));
    let exe = exe.map(|exe| PathBuf::from(demo(exe)));
    let command = exe
        .as_ref()
        .map_or_else(|| name.to_owned(), |exe| exe.display().to_string());
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(started)),
        pid,
        parent: None,
        name: name.to_owned(),
        exe,
        cwd: None,
        command: vec![command],
        started_at: Some(started),
        runtime: Duration::from_secs(3600),
        rss_bytes: 0,
        virtual_bytes: 0,
        cpu_percent: 0.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot {
            connections_available: true,
            ..NetworkSnapshot::default()
        },
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}

/// Builder helpers on a fixture process.
pub(crate) trait Build {
    /// Replace the command line (split on spaces).
    fn cmd(self, line: &str) -> Self;
    /// Set the parent.
    fn child_of(self, parent: &ProcessSnapshot) -> Self;
    /// Set the class.
    fn class(self, class: ProcessSafetyClass) -> Self;
    /// Set the running time.
    fn runtime(self, secs: u64) -> Self;
    /// Set the CPU percent.
    fn cpu(self, percent: f32) -> Self;
    /// Set the bytes written since the last sample.
    fn writes(self, bytes: u64) -> Self;
    /// Set the sockets.
    fn flows(self, flows: Vec<NetFlow>) -> Self;
    /// Set the working directory.
    fn cwd(self, dir: &str) -> Self;
}

impl Build for ProcessSnapshot {
    fn cmd(mut self, line: &str) -> Self {
        self.command = demo(line).split(' ').map(str::to_owned).collect();
        self
    }
    fn child_of(mut self, parent: &ProcessSnapshot) -> Self {
        self.parent = Some(parent.key);
        self
    }
    fn class(mut self, class: ProcessSafetyClass) -> Self {
        self.safety_class = class;
        self
    }
    fn runtime(mut self, secs: u64) -> Self {
        self.runtime = Duration::from_secs(secs);
        self
    }
    fn cpu(mut self, percent: f32) -> Self {
        self.cpu_percent = percent;
        self
    }
    fn writes(mut self, bytes: u64) -> Self {
        self.disk_write_delta = bytes;
        self
    }
    fn flows(mut self, flows: Vec<NetFlow>) -> Self {
        self.network.byte_rate_available = flows.iter().any(|flow| flow.tx_bytes.is_some());
        self.network.flows = flows;
        self
    }
    fn cwd(mut self, dir: &str) -> Self {
        self.cwd = Some(PathBuf::from(demo(dir)));
        self
    }
}

/// An outbound TCP connection from local port `port` to `remote` ("ip:port").
pub(crate) fn out(port: u16, remote: &str, host: &str) -> NetFlow {
    NetFlow {
        proto: NetProto::Tcp,
        local: format!("10.0.0.2:{port}").parse().expect("fixture address"),
        remote: Some(remote.parse().expect("fixture address")),
        state: NetState::Established,
        inbound: false,
        host: host.to_owned(),
        rx_bytes: None,
        tx_bytes: None,
        link: None,
    }
}

/// The same with cumulative byte counts.
pub(crate) fn out_bytes(port: u16, remote: &str, rx: u64, tx: u64) -> NetFlow {
    NetFlow {
        rx_bytes: Some(rx),
        tx_bytes: Some(tx),
        ..out(port, remote, "")
    }
}

/// A TCP listener on `local` ("ip:port").
pub(crate) fn listen(local: &str) -> NetFlow {
    NetFlow {
        proto: NetProto::Tcp,
        local: local.parse().expect("fixture address"),
        remote: None,
        state: NetState::Listen,
        inbound: false,
        host: String::new(),
        rx_bytes: None,
        tx_bytes: None,
        link: None,
    }
}

/// One open path for the injected file runner.
pub(crate) fn hit(path: &str, write: bool) -> OpenFile {
    OpenFile {
        path: PathBuf::from(demo(path)),
        kind: OpenKind::File,
        read: !write,
        write,
    }
}

/// A runner that lists nothing.
pub(crate) fn no_files(keys: &[ProcessKey], _: &Limits, sink: &mut dyn FnMut(ProcessKey, Listing)) {
    for key in keys {
        sink(*key, Listing::Gone);
    }
}

thread_local! {
    static HELD: RefCell<BTreeMap<u32, Vec<OpenFile>>> = const { RefCell::new(BTreeMap::new()) };
    static BATCHES: RefCell<Vec<(usize, bool)>> = const { RefCell::new(Vec::new()) };
}

/// What the `held_files` runner lists for `pid` on this test thread.
pub(crate) fn hold(pid: u32, files: Vec<OpenFile>) {
    HELD.with(|held| held.borrow_mut().insert(pid, files));
}

/// `(size, background)` of every batch the `held_files` runner saw on this thread.
pub(crate) fn batches() -> Vec<(usize, bool)> {
    BATCHES.with(|seen| seen.borrow().clone())
}

/// A runner that lists what `hold` set; other processes are gone.
pub(crate) fn held_files(
    keys: &[ProcessKey],
    limits: &Limits,
    sink: &mut dyn FnMut(ProcessKey, Listing),
) {
    BATCHES.with(|seen| seen.borrow_mut().push((keys.len(), limits.background)));
    for key in keys {
        match HELD.with(|held| held.borrow().get(&key.pid).cloned()) {
            Some(items) => sink(
                *key,
                Listing::Files {
                    items,
                    truncated: false,
                    timed_out: false,
                    skipped: 0,
                },
            ),
            None => sink(*key, Listing::Gone),
        }
    }
}

/// Visible, focused, Inspector closed.
pub(crate) const FOCUSED: TickGate = TickGate {
    visible: true,
    focused: true,
    inspector_open: false,
};

/// A watch, its flow history and a sample kind.
pub(crate) struct Bench {
    /// The engine under test.
    pub watch: Watch,
    /// Flows, as the app keeps them.
    pub flows: FlowHistory,
    /// Kind of every sample.
    pub kind: SampleKind,
}

impl Bench {
    /// A live engine with no file listings and no persistence readings.
    pub(crate) fn new() -> Self {
        Self::with(no_files, Reading::default)
    }

    /// A live engine with an injected file runner and persistence reader.
    pub(crate) fn with(runner: super::files_job::Runner, reader: fn() -> Reading) -> Self {
        Self {
            watch: Watch::for_tests(runner, reader),
            flows: FlowHistory::default(),
            kind: SampleKind::Full,
        }
    }

    /// Feed one sample taken at fixture second `secs`.
    pub(crate) fn sample(&mut self, secs: u64, processes: &[ProcessSnapshot]) {
        let set = ProcessSnapshotSet {
            captured_at: at(secs),
            processes: processes.to_vec(),
            memory: Default::default(),
            cpu: Default::default(),
            total_rss_bytes: 0,
        };
        self.flows.ingest(&set);
        let info = SampleInfo {
            bytes: self.flows.bytes_available(),
            cadence: Duration::from_secs(5),
            kind: self.kind,
        };
        self.watch.on_sample(&set, &self.flows, at(secs), info);
    }

    /// Feed the same processes every 5 s from `from` to `to` inclusive.
    pub(crate) fn run(&mut self, from: u64, to: u64, processes: &[ProcessSnapshot]) {
        for secs in (from..=to).step_by(5) {
            self.sample(secs, processes);
        }
    }

    /// Run file work at `secs`: one tick starts a batch (inline), the next takes it.
    pub(crate) fn files(&mut self, secs: u64) {
        self.watch.tick(None, at(secs), FOCUSED);
        self.watch.tick(None, at(secs), FOCUSED);
    }

    /// Alerts of one rule.
    pub(crate) fn alerts(&self, rule: &str) -> Vec<&Alert> {
        self.watch
            .book
            .alerts
            .iter()
            .filter(|alert| alert.rule.id == rule)
            .collect()
    }

    /// Highest severity of one rule, if it fired.
    pub(crate) fn fired(&self, rule: &str) -> Option<Severity> {
        self.alerts(rule).iter().map(|alert| alert.severity).max()
    }
}
