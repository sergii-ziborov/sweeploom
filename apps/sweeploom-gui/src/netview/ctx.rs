//! What a Network view reads: the flow history, the process list and the scope.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::SystemTime;

use sweeploom_core::{ProcessKey, ProcessSnapshot};
use sweeploom_process::ProcessSnapshotSet;

use super::flow_history::{FlowHistory, FlowRecord};
use super::watch_at::WatchAt;
use crate::app::SweepLoomApp;

/// Read-only inputs of the flows table, the details pane and the map.
pub(crate) struct NetCtx<'a> {
    /// Flows of the last five minutes.
    pub history: &'a FlowHistory,
    /// Latest process sample, for icons and names.
    pub snapshot: Option<&'a ProcessSnapshotSet>,
    /// Processes in scope; `None` means every process.
    pub scope: Option<&'a HashSet<ProcessKey>>,
    /// Order-independent hash of the scope, for cache keys.
    pub scope_hash: u64,
    /// Watch alerts for markers and the node modal's Alerts tab. `None` in the
    /// App Store edition and in tests that do not set it.
    pub watch: Option<&'a crate::watch::Watch>,
    /// The moment the timeline shows, while it shows a past one. Ages count
    /// from it, Watch marks skip alerts that fired later, and the local pause
    /// is off.
    pub at: Option<SystemTime>,
    /// Set when the timeline drives the Pause button of this screen.
    pub rewind: Option<RewindCtx>,
}

/// What the Network toolbar needs of the timeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RewindCtx {
    /// Live flows first seen after the shown moment.
    pub new_flows: usize,
    /// Ends multi-line copies made at a past moment.
    pub suffix: Option<String>,
    /// Why the selected flow is missing from the shown moment.
    pub ghost: Option<String>,
}

/// The timeline's view for a Network screen: `None` when the timeline is off.
/// `at` is the shown time, `None` while live.
pub(crate) fn rewind_of(app: &SweepLoomApp) -> (Option<SystemTime>, Option<RewindCtx>) {
    if app.rewind.is_inert() || !app.prefs.rewind.enabled {
        return (None, None);
    }
    let Some(at) = crate::rewind::shown_at(app) else {
        return (None, Some(RewindCtx::default()));
    };
    let new_flows = (crate::rewind::live(app).flows.iter())
        .filter(|record| record.first_seen > at)
        .count();
    let suffix = crate::rewind::copy_suffix(app);
    (
        Some(at),
        Some(RewindCtx {
            new_flows,
            suffix,
            ghost: None,
        }),
    )
}

/// Order-independent hash of a set of keys.
#[must_use]
pub(crate) fn hash_scope(keys: Option<&HashSet<ProcessKey>>) -> u64 {
    keys.map_or(0, |keys| {
        keys.iter().fold(keys.len() as u64, |acc, key| {
            let mut hasher = DefaultHasher::new();
            key.hash(&mut hasher);
            acc ^ hasher.finish()
        })
    })
}

impl<'a> NetCtx<'a> {
    /// Inputs for `scope`.
    pub(crate) fn new(
        history: &'a FlowHistory,
        snapshot: Option<&'a ProcessSnapshotSet>,
        scope: Option<&'a HashSet<ProcessKey>>,
    ) -> Self {
        Self {
            history,
            snapshot,
            scope,
            scope_hash: hash_scope(scope),
            watch: None,
            at: None,
            rewind: None,
        }
    }

    /// The same inputs with Watch markers on (full edition only).
    #[must_use]
    pub(crate) fn with_watch(mut self, watch: &'a crate::watch::Watch) -> Self {
        self.watch = (!crate::edition::STORE).then_some(watch);
        self
    }

    /// The same inputs drawn for the timeline's state (see [`rewind_of`]).
    #[must_use]
    pub(crate) fn with_rewind(mut self, app: &SweepLoomApp) -> Self {
        (self.at, self.rewind) = rewind_of(app);
        self
    }

    /// The same inputs with the reason the selected flow is not in the shown moment.
    #[must_use]
    pub(crate) fn with_ghost(mut self, text: Option<String>) -> Self {
        if let Some(rewind) = &mut self.rewind {
            rewind.ghost = text;
        }
        self
    }

    /// Why the selected flow is missing from the shown moment.
    pub(crate) fn ghost(&self) -> Option<&str> {
        self.rewind
            .as_ref()
            .and_then(|rewind| rewind.ghost.as_deref())
    }

    /// Ends a multi-line copy made at a past moment.
    pub(crate) fn copy_suffix(&self) -> Option<&str> {
        self.rewind
            .as_ref()
            .and_then(|rewind| rewind.suffix.as_deref())
    }

    /// Watch queries as of the shown moment; `None` without Watch.
    pub(crate) fn alerts(&self) -> Option<WatchAt<'a>> {
        self.watch.map(|watch| WatchAt::new(watch, self.at))
    }

    /// The time ages count from: the shown moment, else now.
    pub(crate) fn view_now(&self) -> SystemTime {
        self.at.unwrap_or_else(SystemTime::now)
    }

    /// A view's own pause. A past moment never freezes: every moment is rebuilt.
    pub(crate) fn local_pause(&self, paused: bool) -> bool {
        paused && self.at.is_none()
    }

    /// Records in scope.
    pub(crate) fn records(&self) -> Box<dyn Iterator<Item = &'a FlowRecord> + 'a> {
        match self.scope {
            Some(keys) => Box::new(self.history.iter_scope(keys)),
            None => Box::new(self.history.iter()),
        }
    }

    /// The processes of the shown sample, by key.
    pub(crate) fn processes(&self) -> HashMap<ProcessKey, &'a ProcessSnapshot> {
        let all = self.snapshot.map(|set| set.processes.iter());
        all.into_iter().flatten().map(|p| (p.key, p)).collect()
    }

    /// System icon file for a process.
    pub(crate) fn icon(&self, key: ProcessKey) -> Option<PathBuf> {
        let set = self.snapshot?;
        let process = set.processes.iter().find(|item| item.key == key)?;
        crate::icon_path::for_process(process, &set.processes)
    }
}
