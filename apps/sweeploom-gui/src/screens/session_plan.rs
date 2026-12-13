//! Session reclaim planner. Selection only; terminate stays explicit.

use std::collections::HashSet;

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, ProcessKey};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::widgets;

/// Planner group: pre-select sessions by RAM, CPU or quiet target. Confirm UI is [`extras`].
pub fn controls(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.label(
        RichText::new("Select for cleanup")
            .size(13.0)
            .color(crate::theme::muted(ui)),
    );
    if app.rewind.is_rewound() {
        // Plans are made against live sessions: a past moment cannot be planned.
        wrap_before(ui, 160.0);
        if widgets::link_chip(ui, "Back to live to plan")
            .on_hover_text("Plans are made against what runs now.")
            .clicked()
        {
            crate::rewind::resume(app);
        }
        ui.disable();
    }
    wrap_before(ui, 215.0);
    if widgets::input_group(
        ui,
        "Free RAM",
        Some((&mut app.targets.free_ram_gb, "GB")),
        "Select",
        "Pre-select forgotten sessions for this much RAM. Terminate is never automatic.",
    ) {
        app.plan_free_ram();
    }
    wrap_before(ui, 215.0);
    if widgets::input_group(
        ui,
        "Cut CPU by",
        Some((&mut app.targets.reduce_cpu, "%")),
        "Select",
        "Pre-select forgotten sessions until this CPU share. Terminate is never automatic.",
    ) {
        app.plan_reduce_cpu();
    }
    wrap_before(ui, 190.0);
    if widgets::input_group(
        ui,
        "Quiet workstation",
        None,
        "Select",
        "Pre-select forgotten sessions. Protects the current project and browsers. Terminate is never automatic.",
    ) {
        app.plan_quiet();
    }
    let (count, rss, cpu) = planned_totals(app);
    let cores = crate::widgets::logical_cores(ui.ctx());
    if let Some(text) = planned_caption(count, rss, cpu, cores) {
        widgets::pill(ui, &format!("Planned {text}"), crate::theme::Tone::Caution);
    }
}

/// Groups are single units in a wrapping row: start a new row when the next
/// one (about `width` pt) would run past the card, so nothing is clipped.
fn wrap_before(ui: &mut egui::Ui, width: f32) {
    if ui.max_rect().right() - ui.cursor().left() < width {
        ui.end_row();
    }
}

/// Confirm / force / planner messages. Hidden when idle.
pub fn extras(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if !app.planned_keys.is_empty() {
        let planned: Vec<LiveSession> = app
            .sessions
            .iter()
            .filter(|session| session_planned(session, &app.planned_keys))
            .cloned()
            .collect();
        if !planned.is_empty() {
            draw_confirm(app, ui, &planned);
        }
    }
    let _ = super::session_actions::draw_force(app, ui);
    if let Some(message) = &app.action_message
        && is_session_message(message)
    {
        ui.label(message);
    }
}

fn planned_totals(app: &SweepLoomApp) -> (usize, u64, f32) {
    if app.planned_keys.is_empty() {
        return (0, 0, 0.0);
    }
    let planned: Vec<&LiveSession> = app
        .sessions
        .iter()
        .filter(|session| session_planned(session, &app.planned_keys))
        .collect();
    let rss = planned
        .iter()
        .map(|session| session.recommendation.estimated_reclaimable_rss)
        .sum();
    let cpu = planned.iter().map(|session| session.cpu_percent).sum();
    (planned.len(), rss, cpu)
}

#[must_use]
fn planned_caption(count: usize, rss: u64, cpu: f32, logical_cores: usize) -> Option<String> {
    (count > 0).then(|| {
        format!(
            "{count} · {} · {}",
            format_bytes(rss),
            crate::format::cpu_percent_label(cpu, logical_cores)
        )
    })
}

fn is_session_message(text: &str) -> bool {
    text.contains("planned")
        || text.starts_with("Asked ")
        || text.starts_with("Stop failed")
        || text.starts_with("Nothing planned")
        || text.starts_with("Enter a size")
}

fn lock_id() -> egui::Id {
    egui::Id::new("session-plan-locked")
}

/// While the timeline shows a past moment the row checkboxes cannot plan.
pub fn lock(ctx: &egui::Context, locked: bool) {
    ctx.data_mut(|data| data.insert_temp(lock_id(), locked));
}

fn locked(ui: &egui::Ui) -> bool {
    ui.data(|data| data.get_temp::<bool>(lock_id()))
        .unwrap_or(false)
}

/// Checkbox for one session row. System-critical stays disabled.
pub fn checkbox(ui: &mut egui::Ui, session: &LiveSession, planned: &mut HashSet<ProcessKey>) {
    let mut on = session_planned(session, planned);
    let enabled = !session.safety.terminate_disabled && !locked(ui);
    let response = widgets::check_enabled(ui, &mut on, enabled);
    if response.changed() {
        set_planned(session, planned, on);
    }
    if locked(ui) {
        response.on_hover_text("Back to live to plan");
    }
}

/// Checkbox that plans every member of a title group.
pub fn checkbox_group(
    ui: &mut egui::Ui,
    sessions: &[LiveSession],
    indexes: &[usize],
    planned: &mut HashSet<ProcessKey>,
) {
    let members: Vec<&LiveSession> = indexes.iter().filter_map(|&i| sessions.get(i)).collect();
    if members.is_empty() {
        return;
    }
    let mut on = members
        .iter()
        .all(|session| session_planned(session, planned));
    let enabled = !locked(ui)
        && members
            .iter()
            .any(|session| !session.safety.terminate_disabled);
    let response = widgets::check_enabled(ui, &mut on, enabled);
    if response.changed() {
        for session in members {
            if !session.safety.terminate_disabled {
                set_planned(session, planned, on);
            }
        }
    }
    if locked(ui) {
        response.on_hover_text("Back to live to plan");
    }
}

/// True when this session is in the current plan.
#[must_use]
pub fn session_planned(session: &LiveSession, planned: &HashSet<ProcessKey>) -> bool {
    session.processes.iter().any(|key| planned.contains(key))
}

fn set_planned(session: &LiveSession, planned: &mut HashSet<ProcessKey>, on: bool) {
    if on {
        planned.extend(session.processes.iter().copied());
    } else {
        for key in &session.processes {
            planned.remove(key);
        }
    }
}

fn draw_confirm(app: &mut SweepLoomApp, ui: &mut egui::Ui, planned: &[LiveSession]) {
    if !app.confirm_planned {
        if widgets::danger_button(ui, "Terminate planned…", true).clicked() {
            // Confirm against what runs now, not against the moment shown.
            crate::rewind::resume(app);
            app.confirm_planned = true;
            app.confirm_terminate = false;
        }
        return;
    }
    if planned.iter().any(|session| {
        session
            .project
            .as_ref()
            .is_some_and(|project| super::session_git::blocked(ui.ctx(), &project.0) == Some(true))
    }) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "WARNING: a planned project has Git changes. Stopping does not discard them.",
        );
    }
    ui.label(format!(
        "Terminate {} planned session(s)? Recommendation never bypasses a blocker.",
        planned.len()
    ));
    ui.horizontal(|ui| {
        if crate::widgets::pointer(ui.button("Cancel")).clicked() {
            app.confirm_planned = false;
        }
        if widgets::apply_button(ui, "Terminate gracefully").clicked() {
            app.terminate_planned();
        }
    });
}

#[path = "session_plan_run.rs"]
mod run;

#[cfg(test)]
mod tests {
    #[test]
    fn explorer_status_stays_off_sessions() {
        assert!(!super::is_session_message("252 candidates"));
        assert!(!super::is_session_message(
            "Folders ready. Building Review in the background…"
        ));
        assert!(super::is_session_message("3 session(s) planned"));
    }

    #[test]
    fn idle_plan_has_no_caption() {
        assert_eq!(super::planned_caption(0, 0, 0.0, 1), None);
        assert_eq!(
            super::planned_caption(2, crate::format::gb(2), 4.0, 1).as_deref(),
            Some("2 · 2.0 GB · 4.0%")
        );
    }
}
