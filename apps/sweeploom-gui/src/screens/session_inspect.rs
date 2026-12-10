//! Session pieces for the Inspector modal: the header facts and the Overview body.

use std::path::PathBuf;

use eframe::egui;
use sweeploom_core::{ProcessKey, SessionId, SessionKind};

use super::session_label;
use super::session_lookup::ProcessIndex;
use crate::app::SweepLoomApp;

/// What the modal header shows about a session.
pub(crate) struct SessionHead {
    /// "vite dev".
    pub title: String,
    /// Status pill label.
    pub status: &'static str,
    /// Session kind.
    pub kind: SessionKind,
    /// File whose icon represents the root process.
    pub icon: Option<PathBuf>,
    /// Project folder, when known.
    pub project: Option<PathBuf>,
    /// Member count.
    pub count: usize,
}

/// Header facts for a live session, or `None` once it has left the sample.
pub(crate) fn head(app: &SweepLoomApp, id: SessionId) -> Option<SessionHead> {
    let session = app.sessions.iter().find(|session| session.id == id)?;
    let processes = app
        .snapshot
        .as_ref()
        .map(|item| item.processes.as_slice())
        .unwrap_or(&[]);
    let index = ProcessIndex::new(processes);
    let icon = session
        .processes
        .first()
        .and_then(|key| index.get(*key))
        .and_then(|process| crate::icon_path::for_process(process, index.all()));
    Some(SessionHead {
        title: session_label::title(session, &index),
        status: session_label::status(session),
        kind: session.kind,
        icon,
        project: session.project.as_ref().map(|project| project.0.clone()),
        count: session.processes.len(),
    })
}

/// Draw the session Overview. Not data-in: it reuses pieces that take the app.
/// Returns the member the user clicked.
pub(crate) fn draw(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    id: SessionId,
    tier: crate::widgets::fit::Tier,
) -> Option<ProcessKey> {
    let session = app
        .sessions
        .iter()
        .find(|session| session.id == id)
        .cloned();
    let Some(session) = session else {
        crate::widgets::caption(ui, "This session is not in the latest sample.");
        return None;
    };
    super::session_detail::body(app, ui, &session, tier)
}

/// The last numbers of a session that has ended.
pub(crate) fn draw_frozen(ui: &mut egui::Ui, session: &sweeploom_core::LiveSession) {
    super::session_detail::frozen(ui, session);
}
