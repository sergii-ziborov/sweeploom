//! Install a finished full sample: history, sessions, flows, Watch and the Inspector.

use std::collections::HashSet;
use std::time::Instant;

use sweeploom_core::{ProcessKey, SessionId};
use sweeploom_process::ProcessSnapshotSet;

use super::SweepLoomApp;
use crate::live;
use crate::watch::{SampleInfo, SampleKind};

impl SweepLoomApp {
    /// Fold a full sample into every live view. Runs on the live state.
    pub(crate) fn install_snapshot(&mut self, mut snapshot: ProcessSnapshotSet) {
        self.sample_period = self.snapshot.as_ref().and_then(|previous| {
            snapshot
                .captured_at
                .duration_since(previous.captured_at)
                .ok()
                .filter(|elapsed| !elapsed.is_zero())
        });
        self.history
            .record(&snapshot.processes, snapshot.captured_at);
        let roots = live::session_roots(self);
        live::rescore(
            &mut self.sessions,
            &mut self.last_busy,
            &mut snapshot,
            self.current_project.as_ref(),
            &roots,
            &mut self.observation,
        );
        let live_keys: HashSet<ProcessKey> = self
            .sessions
            .iter()
            .flat_map(|session| session.processes.iter().copied())
            .collect();
        self.planned_keys.retain(|key| live_keys.contains(key));
        self.helper_keys.retain(|key| live_keys.contains(key));
        let live_sessions: HashSet<SessionId> = self.sessions.iter().map(|item| item.id).collect();
        self.browser
            .tree_ids
            .retain(|id| live_sessions.contains(id));
        if self.tray.is_some() {
            let (cpu, used) = (snapshot.cpu.usage_percent, snapshot.memory.used_bytes);
            self.tray_parts
                .set_meter(Some(crate::app_tray::meter_title(cpu, used)));
            crate::app_tray::publish(self);
        }
        self.net.ingest(&snapshot);
        let info = SampleInfo {
            bytes: self.net.flows.bytes_available(),
            cadence: self.prefs.power.sample_interval(),
            kind: SampleKind::Full,
        };
        self.watch
            .on_sample(&snapshot, &self.net.flows, snapshot.captured_at, info);
        self.inspect.on_sample(&snapshot);
        self.vitals.on_sample(&snapshot);
        self.snapshot = Some(snapshot);
        self.last_sample = Instant::now();
    }
}
