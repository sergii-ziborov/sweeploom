//! Which processes the modal covers, whether they are still running, and the
//! last data seen so an exited subject can keep its numbers.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot, SessionId};

use super::disk_job::MAX_MEMBERS;
use super::{Frozen, Ghost, Open, Scope, Subject};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;

/// Whether the subject is still in the latest sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// In the latest sample, or no sample has arrived yet.
    Running,
    /// Left the sample while the modal was open.
    Gone(Duration),
    /// Opened after it ended.
    Ended,
    /// Rewound: not in the moment the timeline shows (not started yet, or ended
    /// before it). Whether it runs now is a separate question.
    Absent,
}

/// The process the body is about: the process itself, or a narrowed member.
pub(super) fn target(open: &Open) -> Option<ProcessKey> {
    match (open.subject, open.scope) {
        (Subject::Process(key), _) | (Subject::Session(_), Scope::One(key)) => Some(key),
        (Subject::Session(_), Scope::All) => None,
    }
}

/// Keys the current scope covers.
pub(super) fn keys(open: &Open, app: &SweepLoomApp) -> Vec<ProcessKey> {
    match (open.subject, open.scope) {
        (_, Scope::One(key)) | (Subject::Process(key), _) => vec![key],
        (Subject::Session(id), Scope::All) => session_of(app, id)
            .map(|session| session.processes.clone())
            .or_else(|| {
                // What was last seen live says nothing about a past moment.
                open.last
                    .as_ref()
                    .filter(|_| !app.rewind.is_rewound())
                    .and_then(|last| last.session.as_ref())
                    .map(|session| session.processes.clone())
            })
            .unwrap_or_default(),
    }
}

/// Keys the background jobs (open files, I/O) work on. They only ever read the
/// machine as it is now, so while rewound the scope comes from the live state.
pub(super) fn job_keys(open: &Open, app: &SweepLoomApp) -> Vec<ProcessKey> {
    if !app.rewind.is_rewound() {
        return keys(open, app);
    }
    let live = crate::rewind::live(app);
    match (open.subject, open.scope) {
        (_, Scope::One(key)) | (Subject::Process(key), _) => vec![key],
        (Subject::Session(id), Scope::All) => live
            .sessions
            .iter()
            .find(|session| session.id == id)
            .map(|session| session.processes.clone())
            .unwrap_or_default(),
    }
}

/// Whether the subject runs now, whatever moment the screens show.
pub(super) fn running_now(open: &Open, app: &SweepLoomApp) -> bool {
    let live = crate::rewind::live(app);
    let Some(snapshot) = live.snapshot else {
        return true;
    };
    match target(open) {
        Some(key) => snapshot.processes.iter().any(|process| process.key == key),
        None => match open.subject {
            Subject::Session(id) => live.sessions.iter().any(|session| session.id == id),
            Subject::Process(_) => false,
        },
    }
}

/// Up to [`MAX_MEMBERS`] keys for the open-files job, largest memory first.
pub(super) fn disk_keys(keys: &[ProcessKey], app: &SweepLoomApp) -> Vec<ProcessKey> {
    if keys.len() <= MAX_MEMBERS {
        return keys.to_vec();
    }
    let live = crate::rewind::live(app).snapshot;
    let rss = |key: &ProcessKey| {
        live.and_then(|snapshot| snapshot.processes.iter().find(|p| p.key == *key))
            .map_or(0, |process| process.rss_bytes)
    };
    let mut sorted = keys.to_vec();
    sorted.sort_by_key(|key| std::cmp::Reverse(rss(key)));
    sorted.truncate(MAX_MEMBERS);
    sorted
}

pub(super) fn session_of(app: &SweepLoomApp, id: SessionId) -> Option<&LiveSession> {
    app.sessions.iter().find(|session| session.id == id)
}

pub(super) fn process_of(app: &SweepLoomApp, key: ProcessKey) -> Option<&ProcessSnapshot> {
    app.snapshot
        .as_ref()?
        .processes
        .iter()
        .find(|process| process.key == key)
}

/// The process to describe: live, or the last one seen.
pub(super) fn shown_process<'a>(
    open: &'a Open,
    app: &'a SweepLoomApp,
) -> Option<&'a ProcessSnapshot> {
    let key = target(open)?;
    process_of(app, key).or_else(|| {
        // The last live sample is not what the moment shown held.
        if app.rewind.is_rewound() {
            return None;
        }
        open.last
            .as_ref()?
            .processes
            .iter()
            .find(|process| process.key == key)
    })
}

fn alive(open: &Open, app: &SweepLoomApp) -> bool {
    if app.snapshot.is_none() {
        return true;
    }
    match target(open) {
        Some(key) => process_of(app, key).is_some(),
        None => match open.subject {
            Subject::Session(id) => session_of(app, id).is_some(),
            Subject::Process(_) => false,
        },
    }
}

/// State of the subject for this frame.
pub(super) fn state(open: &Open, app: &SweepLoomApp) -> State {
    if alive(open, app) {
        return State::Running;
    }
    if app.rewind.is_rewound() {
        return State::Absent;
    }
    open.gone_since
        .map_or(State::Ended, |since| State::Gone(since.elapsed()))
}

/// Keep `last` fresh while the subject runs; note when it leaves.
pub(super) fn refresh(open: &mut Open, app: &SweepLoomApp) {
    // A past moment never decides that the subject has left: the bookkeeping
    // (`gone_since`, `ghost`, `last`) belongs to live samples (D10).
    if app.rewind.is_rewound() {
        return;
    }
    let Some(snapshot) = &app.snapshot else {
        return;
    };
    if alive(open, app) {
        open.gone_since = None;
        if open.last_at != Some(snapshot.captured_at) {
            open.last = Some(freeze(open, app));
            open.last_at = Some(snapshot.captured_at);
        }
        return;
    }
    if open.gone_since.is_none() && open.last.is_some() {
        open.gone_since = Some(Instant::now());
        if open.ghost.is_none() {
            open.ghost = ghost_from_last(open);
        }
    }
}

fn freeze(open: &Open, app: &SweepLoomApp) -> Frozen {
    let session = match open.subject {
        Subject::Session(id) => session_of(app, id).cloned(),
        Subject::Process(_) => None,
    };
    let keep = target(open).or_else(|| session.as_ref()?.processes.first().copied());
    Frozen {
        processes: keep
            .and_then(|key| process_of(app, key))
            .cloned()
            .into_iter()
            .collect(),
        session,
    }
}

fn ghost_from_last(open: &Open) -> Option<Ghost> {
    let process = open.last.as_ref()?.processes.first()?;
    Some(Ghost {
        name: process.name.clone(),
        pid: process.pid,
        started: process.started_at.or_else(|| process.key.started_at())?,
        // Only reached from efresh, which never runs while rewound.
        ended: Some(SystemTime::now()),
    })
}

/// "name · pid · 412 MB", for the scope list.
pub(super) fn member_label(process: &ProcessSnapshot) -> String {
    format!(
        "{} · {} · {}",
        process.name,
        process.pid,
        format_bytes(process.rss_bytes)
    )
}

/// Members of a session, largest memory first, as (key, label).
pub(super) fn members(app: &SweepLoomApp, session: &LiveSession) -> Vec<(ProcessKey, String)> {
    let Some(snapshot) = &app.snapshot else {
        return Vec::new();
    };
    let mut found: Vec<&ProcessSnapshot> = snapshot
        .processes
        .iter()
        .filter(|process| session.processes.contains(&process.key))
        .collect();
    found.sort_by_key(|process| std::cmp::Reverse(process.rss_bytes));
    found
        .into_iter()
        .map(|process| (process.key, member_label(process)))
        .collect()
}

/// "All 7 processes", then each member. Returns the new scope when picked.
pub(super) fn combo(
    ui: &mut egui::Ui,
    scope: Scope,
    members: &[(ProcessKey, String)],
) -> Option<Scope> {
    let all = format!("All {} processes", members.len());
    let current = match scope {
        Scope::All => all.clone(),
        Scope::One(key) => members
            .iter()
            .find(|(member, _)| *member == key)
            .map_or_else(|| format!("pid {}", key.pid), |(_, label)| label.clone()),
    };
    let mut picked = None;
    // The caller lays out right to left, so the combo goes first and the label lands before it.
    egui::ComboBox::from_id_salt("inspect-scope")
        .selected_text(current)
        .width(230.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(scope == Scope::All, all).clicked() {
                picked = Some(Scope::All);
            }
            for (key, label) in members {
                let selected = scope == Scope::One(*key);
                if ui.selectable_label(selected, label).clicked() {
                    picked = Some(Scope::One(*key));
                }
            }
        });
    ui.label(RichText::new("Scope").size(12.5).color(theme::muted(ui)));
    picked.filter(|next| *next != scope)
}
