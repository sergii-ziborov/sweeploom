//! What the modal header says: icon, title, chips, subtitle and the scope list.

use std::path::PathBuf;

use sweeploom_core::{ProcessKey, ProcessSnapshot, SessionId, SessionKind};

use super::scope::{self, State};
use super::view::SessionLink;
use super::{Open, Scope, Subject, facts, ghost};
use crate::app::SweepLoomApp;
use crate::theme::Tone;
use crate::watch::{AlertId, Query, Severity};

/// Process or session icon inputs.
pub(super) struct Icon {
    pub title: String,
    pub kind: Option<SessionKind>,
    pub path: Option<PathBuf>,
}

/// Everything the header draws.
pub(super) struct HeaderModel {
    pub icon: Icon,
    /// Session title shown as a link before the process, when narrowed.
    pub crumb: Option<String>,
    pub title: String,
    pub pid: Option<u32>,
    pub chips: Vec<(String, Tone)>,
    pub status: Option<&'static str>,
    pub part_of: Option<SessionLink>,
    pub subtitle: String,
    pub combo: Option<(Scope, Vec<(ProcessKey, String)>)>,
    pub target: Option<ProcessKey>,
    /// Watch alerts about the subject: chip text, tone and the alert to open.
    pub alert: Option<(String, Tone, AlertId)>,
    /// Rewound: the time shown, `14:03:12`. The header says "As of" and offers Back to live.
    pub as_of: Option<String>,
}

/// Gather the header inputs for the current subject and scope.
pub(super) fn model(app: &SweepLoomApp, open: &Open, state: State) -> HeaderModel {
    let mut model = match open.subject {
        Subject::Process(_) => process_model(app, open, state),
        Subject::Session(id) => session_model(app, open, state, id),
    };
    model.alert = alert_chip(app, open);
    model.as_of = crate::rewind::shown_at(app).map(crate::rewind::hms);
    if state == State::Absent
        && let Some(absent) = super::rewind_view::absent(app, open)
    {
        model.chips = vec![("Not running then".to_owned(), Tone::Muted)];
        model.subtitle = absent.text;
    }
    model
}

/// "N alerts" for the processes in scope: Warn when any is High, else Caution.
fn alert_chip(app: &SweepLoomApp, open: &Open) -> Option<(String, Tone, AlertId)> {
    let keys = scope::keys(open, app);
    let briefs = app.watch.alerts_for(Query::Process(&keys));
    let top = briefs.first()?;
    let tone = if top.severity == Severity::High {
        Tone::Warn
    } else {
        Tone::Caution
    };
    let text = match briefs.len() {
        1 => "1 alert".to_owned(),
        n => format!("{n} alerts"),
    };
    Some((text, tone, top.id))
}

fn icon_of(app: &SweepLoomApp, process: &ProcessSnapshot, kind: Option<SessionKind>) -> Icon {
    let all = app
        .snapshot
        .as_ref()
        .map(|s| s.processes.as_slice())
        .unwrap_or(&[]);
    Icon {
        title: process.name.clone(),
        kind,
        path: crate::icon_path::for_process(process, all),
    }
}

fn state_chips(process: &ProcessSnapshot, state: State) -> Vec<(String, Tone)> {
    let mut chips = vec![(
        facts::role_of(process.safety_class).to_owned(),
        facts::role_tone(process.safety_class),
    )];
    match state {
        State::Running => {
            let (label, tone) = facts::activity_of(process);
            chips.push((label.to_owned(), tone));
        }
        State::Gone(_) => chips.push(("Exited".to_owned(), Tone::Caution)),
        State::Ended => chips.push(("Ended".to_owned(), Tone::Muted)),
        State::Absent => chips.push(("Not running then".to_owned(), Tone::Muted)),
    }
    chips
}

fn started_line(app: &SweepLoomApp, process: &ProcessSnapshot) -> String {
    let started = facts::started_known(process).map(|ago| format!("started {ago}"));
    let cwd = process
        .cwd
        .as_ref()
        .map(|cwd| facts::tilde(cwd, &app.locations.home));
    [cwd, started]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn process_model(app: &SweepLoomApp, open: &Open, state: State) -> HeaderModel {
    let target = scope::target(open);
    let mut model = blank(target);
    if let Some(process) = scope::shown_process(open, app) {
        model.icon = icon_of(app, process, None);
        model.title.clone_from(&process.name);
        model.pid = Some(process.pid);
        model.chips = state_chips(process, state);
        model.subtitle = started_line(app, process);
        model.part_of = super::view::session_link(app, open, process);
        return model;
    }
    if app.rewind.is_rewound() {
        // Presence at the moment shown comes from the timeline, never from `open.ghost`.
        // The name comes from the live process when there is one: the moment shown lacks it.
        let live = crate::rewind::live(app).snapshot;
        let name = target.and_then(|key| {
            live.and_then(|s| s.processes.iter().find(|process| process.key == key))
                .map(|process| process.name.clone())
        });
        model.title = name.clone().unwrap_or_else(|| {
            target.map_or_else(
                || "Process".to_owned(),
                |key| format!("Process {}", key.pid),
            )
        });
        model.icon.title = name.unwrap_or_default();
        model.pid = target.map(|key| key.pid);
    } else if let Some(ghost) = &open.ghost {
        model.icon.title.clone_from(&ghost.name);
        model.title.clone_from(&ghost.name);
        model.pid = Some(ghost.pid);
        model.chips = vec![("Ended".to_owned(), Tone::Muted)];
        model.subtitle = ghost::ended_text(ghost, crate::rewind::view_now(app));
    } else if let Some(key) = target {
        model.title = format!("Process {}", key.pid);
        model.pid = Some(key.pid);
    }
    model
}

fn session_model(app: &SweepLoomApp, open: &Open, state: State, id: SessionId) -> HeaderModel {
    let mut model = blank(scope::target(open));
    let head = crate::screens::session_head(app, id);
    let frozen = open.last.as_ref().and_then(|last| last.session.as_ref());
    let title = head
        .as_ref()
        .map(|head| head.title.clone())
        .or_else(|| frozen.map(|session| session.label().to_owned()))
        .unwrap_or_else(|| "Session".to_owned());
    let count = head
        .as_ref()
        .map(|head| head.count)
        .or_else(|| frozen.map(|session| session.processes.len()))
        .unwrap_or(0);
    model.icon = Icon {
        title: title.clone(),
        kind: head
            .as_ref()
            .map(|head| head.kind)
            .or_else(|| frozen.map(|s| s.kind)),
        path: head.as_ref().and_then(|head| head.icon.clone()),
    };
    if let Some(live) = scope::session_of(app, id) {
        model.combo = (count > 1).then(|| (open.scope, scope::members(app, live)));
    }
    if let Scope::One(_) = open.scope
        && let Some(process) = scope::shown_process(open, app)
    {
        model.crumb = Some(title);
        model.title.clone_from(&process.name);
        model.pid = Some(process.pid);
        model.chips = state_chips(process, state);
        model.icon = icon_of(app, process, None);
        model.subtitle = started_line(app, process);
        return model;
    }
    model.title = format!(
        "{title} · {count} {}",
        if count == 1 { "process" } else { "processes" }
    );
    model.status = head.as_ref().map(|head| head.status);
    model.subtitle = head
        .and_then(|head| head.project)
        .map(|project| facts::tilde(&project, &app.locations.home))
        .unwrap_or_default();
    model
}

fn blank(target: Option<ProcessKey>) -> HeaderModel {
    HeaderModel {
        icon: Icon {
            title: String::new(),
            kind: None,
            path: None,
        },
        crumb: None,
        title: "Process".to_owned(),
        pid: None,
        chips: Vec::new(),
        status: None,
        part_of: None,
        subtitle: String::new(),
        combo: None,
        target,
        alert: None,
        as_of: None,
    }
}
