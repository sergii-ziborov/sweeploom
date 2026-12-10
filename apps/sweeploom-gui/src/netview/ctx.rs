//! What a Network view reads: the flow history, the process list and the scope.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use super::flow_history::{FlowHistory, FlowRecord};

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
        }
    }

    /// The same inputs with Watch markers on (full edition only).
    #[must_use]
    pub(crate) fn with_watch(mut self, watch: &'a crate::watch::Watch) -> Self {
        self.watch = (!crate::edition::STORE).then_some(watch);
        self
    }

    /// Records in scope.
    pub(crate) fn records(&self) -> Box<dyn Iterator<Item = &'a FlowRecord> + 'a> {
        match self.scope {
            Some(keys) => Box::new(self.history.iter_scope(keys)),
            None => Box::new(self.history.iter()),
        }
    }

    /// System icon file for a process.
    pub(crate) fn icon(&self, key: ProcessKey) -> Option<PathBuf> {
        let set = self.snapshot?;
        let process = set.processes.iter().find(|item| item.key == key)?;
        crate::icon_path::for_process(process, &set.processes)
    }
}
