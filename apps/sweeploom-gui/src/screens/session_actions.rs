//! Explicit session terminate. Never automatic. Git dirty is a warning.

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, PendingTermination, SessionKind};
use sweeploom_platform::ProcessControlCapabilities;
use sweeploom_process::{
    SysinfoProcessControl, force_stop_session, still_running, stop_session_gracefully,
};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;

pub fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) {
    if session.safety.terminate_disabled || session.kind == SessionKind::Browser {
        return;
    }
    if let Some(project) = &session.project
        && super::session_git::blocked(ui.ctx(), &project.0) == Some(true)
    {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "WARNING: project has Git changes. Stopping the session does not discard them.",
        );
    }
    ui.horizontal(|ui| {
        let mut button = crate::widgets::danger_button(ui, "Terminate session", true);
        if app.rewind.is_rewound() {
            button = button.on_hover_text(
                "Acts on the process as it is now. SweepLoom goes back to live first.",
            );
        }
        if button.clicked() {
            terminate_click(app, session);
        }
    });
    if !app.confirm_terminate {
        if let Some(message) = &app.action_message {
            ui.label(message);
        }
        return;
    }
    let Some(pending) = app.pending_stop.clone() else {
        app.confirm_terminate = false;
        return;
    };
    // Validity and the question come from the live session, never the one on
    // screen: a click while rewound resumes within this very frame (D5).
    let (members, label, rss) = crate::rewind::live_session(app, session.id).map_or_else(
        || (Vec::new(), session.label().to_owned(), session.rss_bytes),
        |live| {
            (
                live.processes.clone(),
                live.label().to_owned(),
                live.rss_bytes,
            )
        },
    );
    if !pending.still_valid(&members) {
        app.pending_stop = None;
        app.confirm_terminate = false;
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Confirmation cancelled: the session membership changed.",
        );
        return;
    }
    ui.label(format!(
        "Terminate {} ({} frozen process keys, {})?",
        label,
        pending.approved_keys.len(),
        format_bytes(rss)
    ));
    let graceful = ProcessControlCapabilities::host().graceful_stop;
    ui.horizontal(|ui| {
        if crate::widgets::pointer(ui.button("Cancel")).clicked() {
            app.confirm_terminate = false;
            app.pending_stop = None;
        }
        if graceful {
            if crate::widgets::apply_button(ui, "Terminate gracefully").clicked() {
                apply_stop(app, &pending.approved_keys, false);
            }
        } else {
            ui.label(
                RichText::new("Graceful stop is unsupported on Windows.")
                    .color(ui.visuals().warn_fg_color),
            );
        }
    });
}

pub(crate) fn draw_force(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> bool {
    let Some(pending) = &app.pending_force else {
        return false;
    };
    // What is still running is always the live set, rewound or not (D5).
    let running = crate::rewind::live(app).snapshot;
    let live = running
        .map(|item| still_running(pending, &item.processes))
        .unwrap_or_default();
    if live.is_empty() {
        app.pending_force = None;
        app.confirm_force = false;
        return false;
    }
    ui.colored_label(
        ui.visuals().warn_fg_color,
        format!(
            "{} process(es) still live after graceful stop. Force-kill is never automatic.",
            live.len()
        ),
    );
    if !app.confirm_force {
        if crate::widgets::danger_button(ui, "Force kill remaining…", true).clicked() {
            app.confirm_force = true;
        }
        return true;
    }
    ui.horizontal(|ui| {
        if crate::widgets::pointer(ui.button("Cancel")).clicked() {
            app.confirm_force = false;
        }
        if crate::widgets::pointer(
            ui.add(
                egui::Button::new(
                    RichText::new("Force kill")
                        .color(egui::Color32::WHITE)
                        .strong(),
                )
                .fill(crate::theme::warn()),
            ),
        )
        .clicked()
        {
            let keys = app.pending_force.clone().unwrap_or_default();
            apply_stop(app, &keys, true);
        }
    });
    true
}

/// The Terminate click. While rewound it goes back to live first, finds the
/// session in the live state, and only then opens the usual confirmation.
fn terminate_click(app: &mut SweepLoomApp, session: &LiveSession) {
    let live = if app.rewind.is_rewound() {
        let span = crate::rewind::lifetime(app, &sweeploom_rewind::Subject::Session(session.id));
        let said = not_running_text(app, session, span);
        crate::rewind::resume(app);
        match crate::rewind::live_session(app, session.id) {
            Some(found) => found.clone(),
            None => {
                app.action_message = Some(said);
                return;
            }
        }
    } else {
        session.clone()
    };
    let root = live.processes.first().copied();
    app.pending_stop = root.and_then(|root| PendingTermination::freeze(root, &live.processes));
    app.confirm_terminate = app.pending_stop.is_some();
    app.confirm_force = false;
    if app.pending_stop.is_none() {
        app.action_message =
            Some("Cannot confirm: a process is missing a stable start time.".to_owned());
    }
}

/// "node.exe (pid 4312) is not running now (exited 14:05:40)".
fn not_running_text(
    app: &SweepLoomApp,
    session: &LiveSession,
    span: Option<(std::time::SystemTime, std::time::SystemTime)>,
) -> String {
    let root = session.processes.first().copied();
    let name = root
        .and_then(|key| crate::rewind::shown_name(app, key))
        .unwrap_or_else(|| session.label().to_owned());
    let pid = root.map_or_else(String::new, |key| format!(" (pid {})", key.pid));
    let exited = span.map_or_else(String::new, |(_, last)| {
        format!(" (exited {})", crate::rewind::hms(last))
    });
    format!("{name}{pid} is not running now{exited}")
}

pub(crate) fn apply_stop(app: &mut SweepLoomApp, keys: &[sweeploom_core::ProcessKey], force: bool) {
    // The execution chokepoint: a rewound click never stops anything (defense in depth).
    if !crate::rewind::guard_present(app) {
        return;
    }
    let control = SysinfoProcessControl::new();
    app.action_message = Some(if force {
        match force_stop_session(keys, &control) {
            Ok(()) => format!("Force-killed {} process key(s).", keys.len()),
            Err(error) => format!("Force kill failed: {error}"),
        }
    } else {
        match stop_session_gracefully(keys, &control) {
            Ok(()) => format!("Asked {} processes to stop.", keys.len()),
            Err(error) => format!("Stop failed: {error}"),
        }
    });
    app.pending_force = Some(keys.to_vec());
    app.confirm_terminate = false;
    app.pending_stop = None;
    app.confirm_force = false;
    app.confirm_planned = false;
    app.confirm_helpers = false;
}

#[cfg(test)]
#[path = "session_actions_tests.rs"]
mod tests;
