//! Side information that goes to the worker after each live sample: the UI's
//! own scores, host meters, fired alerts and the attribution roots.
//!
//! The worker groups every sample itself. These notes only correct what it
//! cannot know: the idle clock, alerts and the project roots the UI uses.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::ProjectId;
use sweeploom_rewind::{AlertNote, HostAt, Level, Note, ScoreNote, SessionScore};

use crate::app::SweepLoomApp;
use crate::watch::{SampleKind, Severity};

/// What was sent, for tests.
#[derive(Default)]
pub(crate) struct Sent {
    pub roots: u32,
    pub scores: u32,
    pub alerts: u32,
}

/// The feed's memory between samples.
pub(crate) struct Feed {
    roots: Option<(Vec<PathBuf>, Option<ProjectId>)>,
    pub(super) last_alert: SystemTime,
    last_host: HostAt,
    pub sent: Sent,
}

impl Feed {
    pub(super) fn new() -> Self {
        Self {
            roots: None,
            // Alerts loaded from disk at launch are not part of the timeline.
            last_alert: SystemTime::now(),
            last_host: HostAt::default(),
            sent: Sent::default(),
        }
    }

    /// Forget what was sent, after a clear.
    pub(super) fn reset(&mut self) {
        self.roots = None;
        self.last_host = HostAt::default();
    }

    /// The meters of the newest sample, for a pause at now.
    pub(super) fn last_host(&self) -> HostAt {
        self.last_host
    }
}

fn level(severity: Severity) -> Level {
    match severity {
        Severity::High => Level::High,
        Severity::Medium => Level::Medium,
        Severity::Low | Severity::Info => Level::Low,
    }
}

/// Host meters at the moment of the sample. The vitals sampler that feeds the
/// Overview Network and GPU tiles is not on this base, so there are none yet.
fn host_now(_app: &SweepLoomApp) -> Option<HostAt> {
    None
}

/// Called from `finish_live` for every kind of sample, on live state. `at` is
/// the sample's `captured_at`, when it produced one.
pub(crate) fn after_sample(app: &mut SweepLoomApp, kind: &SampleKind, at: Option<SystemTime>) {
    if app.rewind.handle.is_none() {
        return;
    }
    let roots = (*kind == SampleKind::Full).then(|| crate::live::session_roots(app));
    let scores = (*kind == SampleKind::Full)
        .then(|| {
            let at = app.snapshot.as_ref().map(|snapshot| snapshot.captured_at)?;
            let scores = app.sessions.iter().map(|session| SessionScore {
                id: session.id,
                activity: session.activity,
                recommendation: session.recommendation,
                last_activity: session.observed_last_activity,
            });
            Some(ScoreNote {
                at,
                scores: scores.collect(),
            })
        })
        .flatten();
    let fired = app.watch.fired_since(app.rewind.feed.last_alert);
    let host = host_now(app).zip(at);
    let Some(handle) = app.rewind.handle.as_ref() else {
        return;
    };
    let feed = &mut app.rewind.feed;
    if let Some(roots) = roots {
        let key = (roots.projects.clone(), roots.current_project.clone());
        if feed.roots.as_ref() != Some(&key) {
            feed.roots = Some(key);
            feed.sent.roots += 1;
            handle.note(Note::Roots(Arc::new(roots)));
        }
    }
    if let Some(score) = scores {
        feed.sent.scores += 1;
        handle.note(Note::Score(score));
    }
    if let Some((meters, at)) = host {
        feed.last_host = meters;
        handle.note(Note::Host(sweeploom_rewind::HostNote { at, host: meters }));
    }
    for alert in fired {
        feed.last_alert = feed.last_alert.max(alert.first_seen);
        feed.sent.alerts += 1;
        handle.note(Note::Alert(AlertNote {
            at: alert.first_seen,
            id: alert.id,
            level: level(alert.severity),
            title: Arc::from(alert.title.as_str()),
        }));
    }
}
