//! The Inspector while the timeline shows a past moment: what it says about a
//! subject that is not in that moment, and the present-tense stop check.
//!
//! Everything here is computed per frame from the timeline. Nothing is written
//! into `Open.ghost` or `Open.gone_since`: those belong to live samples (D10).

use std::time::SystemTime;

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_rewind::{Presence, Subject as Timeline};

use super::{Action, Open, Scope, Subject, parts, scope};
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets;

/// What the Inspector says about a subject that the shown moment lacks.
pub(super) struct Absent {
    /// "Not started yet at 14:03:12 (started 14:04:10)".
    pub text: String,
    /// The time to jump to: when it started, or when it was last seen.
    pub jump: Option<SystemTime>,
}

/// The subject as the timeline knows it.
pub(super) fn timeline_subject(open: &Open) -> Timeline {
    match (open.subject, open.scope) {
        (_, Scope::One(key)) | (Subject::Process(key), _) => Timeline::Process(key),
        (Subject::Session(id), Scope::All) => Timeline::Session(id),
    }
}

/// Where the subject stands at the moment shown. None while live.
pub(super) fn absent(app: &SweepLoomApp, open: &Open) -> Option<Absent> {
    let shown = crate::rewind::shown_at(app)?;
    let at = crate::rewind::hms(shown);
    Some(
        match crate::rewind::presence(app, &timeline_subject(open)) {
            Presence::NotYet { from } => Absent {
                text: format!(
                    "Not started yet at {at} (started {})",
                    crate::rewind::hms(from)
                ),
                jump: Some(from),
            },
            Presence::Gone { at: left } => Absent {
                text: format!(
                    "Ended {} before {at}",
                    crate::rewind::ago(shown.duration_since(left).unwrap_or_default())
                ),
                jump: Some(left),
            },
            Presence::Present | Presence::Unknown => Absent {
                text: format!("Not in the sample at {at}"),
                jump: None,
            },
        },
    )
}

/// Banner, the jump link and a hint, in place of the body of a subject that
/// the shown moment lacks.
pub(super) fn draw_absent(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    open: &Open,
    actions: &mut Vec<Action>,
) {
    let Some(said) = absent(app, open) else {
        return;
    };
    parts::banner(ui, Tone::Caution, &said.text);
    ui.add_space(theme::MD);
    if let Some(at) = said.jump
        && widgets::link_chip(ui, &format!("Jump to {}", crate::rewind::hms(at))).clicked()
    {
        actions.push(Action::Seek(at));
    }
    ui.add_space(theme::SM);
    widgets::caption(ui, "Back to live to see it as it is now.");
}

/// "node.exe (pid 4312) is not running now (exited 14:05:40)".
pub(super) fn not_running_text(app: &SweepLoomApp, key: ProcessKey) -> String {
    let name = crate::rewind::shown_name(app, key).unwrap_or_else(|| "Process".to_owned());
    let exited = crate::rewind::lifetime(app, &Timeline::Process(key))
        .map_or_else(String::new, |(_, last)| {
            format!(" (exited {})", crate::rewind::hms(last))
        });
    format!("{name} (pid {}) is not running now{exited}", key.pid)
}

/// The Stop button was clicked while rewound: go back to live first, find the
/// process in the live state, and only then ask. True when the question opens.
pub(super) fn confirm_stop(app: &mut SweepLoomApp, open: &mut Open) -> bool {
    if !app.rewind.is_rewound() {
        return true;
    }
    let said = scope::target(open).map(|key| not_running_text(app, key));
    crate::rewind::resume(app);
    let gone = scope::target(open).is_some_and(|key| scope::process_of(app, key).is_none());
    if gone {
        open.note = said;
    }
    !gone
}
