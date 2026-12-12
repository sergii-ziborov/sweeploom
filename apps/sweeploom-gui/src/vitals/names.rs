//! Process and session lookups for the Apps tabs: names, which session a process belongs to, and
//! the rows both CPU and memory tables start from.

use std::collections::HashMap;

use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot};

use crate::app::SweepLoomApp;

/// Processes of the latest snapshot and the session each belongs to.
pub(super) struct Index<'a> {
    pub procs: &'a [ProcessSnapshot],
    owner: HashMap<ProcessKey, &'a LiveSession>,
    by_key: HashMap<ProcessKey, &'a ProcessSnapshot>,
}

impl<'a> Index<'a> {
    /// Build from the app's snapshot and sessions.
    pub(super) fn new(app: &'a SweepLoomApp) -> Self {
        let procs = app
            .snapshot
            .as_ref()
            .map_or(&[][..], |s| s.processes.as_slice());
        let mut owner = HashMap::new();
        for session in &app.sessions {
            for key in &session.processes {
                owner.insert(*key, session);
            }
        }
        let by_key = procs.iter().map(|p| (p.key, p)).collect();
        Self {
            procs,
            owner,
            by_key,
        }
    }

    /// The session a process belongs to.
    pub(super) fn session_of(&self, key: ProcessKey) -> Option<&'a LiveSession> {
        self.owner.get(&key).copied()
    }

    /// A short label for a session: its kind and its main process.
    pub(super) fn title(&self, session: &LiveSession) -> String {
        let main = session
            .processes
            .iter()
            .filter_map(|key| self.by_key.get(key))
            .max_by_key(|p| p.rss_bytes)
            .map(|p| p.name.as_str());
        match main {
            Some(name) => format!("{} · {name}", session.kind.label()),
            None => session.kind.label().to_owned(),
        }
    }

    /// Session label of a process, or "—".
    pub(super) fn session_label(&self, key: ProcessKey) -> String {
        self.session_of(key)
            .map_or_else(|| "—".to_owned(), |s| s.kind.label().to_owned())
    }
}
