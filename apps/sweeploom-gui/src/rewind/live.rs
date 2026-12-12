//! Decision sites read live state, always.
//!
//! The screens draw what is shown, which may be a past moment. Anything that
//! decides whether something is in use, builds a plan, freezes a stop target,
//! starts a job or counts "now" reads through here instead.

use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot, SessionId};
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::netview::FlowHistory;

/// A borrow of the live state.
pub(crate) struct LiveRef<'a> {
    /// The newest live sample, if there is one.
    pub snapshot: Option<&'a ProcessSnapshotSet>,
    /// Live sessions.
    pub sessions: &'a [LiveSession],
    /// Live flow history.
    pub flows: &'a FlowHistory,
}

/// The live state: the stash while rewound, else the fields themselves.
///
/// Inside `with_live` the fields already hold live state and the stash holds
/// the shown moment, so the fields are the answer there too.
pub(crate) fn live(app: &SweepLoomApp) -> LiveRef<'_> {
    match app.rewind.stash() {
        Some(stash) => LiveRef {
            snapshot: stash.snapshot.as_ref(),
            sessions: &stash.sessions,
            flows: &stash.flows,
        },
        None => LiveRef {
            snapshot: app.snapshot.as_ref(),
            sessions: &app.sessions,
            flows: &app.net.flows,
        },
    }
}

/// Live processes, cloned for a background job.
pub(crate) fn live_processes(app: &SweepLoomApp) -> Option<Vec<ProcessSnapshot>> {
    live(app)
        .snapshot
        .map(|snapshot| snapshot.processes.clone())
}

/// The live session with `id`.
pub(crate) fn live_session(app: &SweepLoomApp, id: SessionId) -> Option<&LiveSession> {
    live(app).sessions.iter().find(|session| session.id == id)
}

/// The live process with `key`. A reused pid never matches: the key carries the start time.
pub(crate) fn live_process(app: &SweepLoomApp, key: ProcessKey) -> Option<&ProcessSnapshot> {
    live(app)
        .snapshot
        .and_then(|snapshot| snapshot.processes.iter().find(|process| process.key == key))
}
