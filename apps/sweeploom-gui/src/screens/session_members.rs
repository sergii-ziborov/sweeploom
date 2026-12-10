//! Member processes of a logical session. Helpers can be stopped without the root.

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, ProcessKey, ProcessSafetyClass, ProcessSnapshot, SessionKind};
use sweeploom_session::classify_process;

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::nav::Nav;
use crate::widgets::pointer;

/// Member list. Returns the member whose row was clicked.
pub fn draw(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    session: &LiveSession,
) -> Option<ProcessKey> {
    let root = session.processes.first().copied();
    let mut selected = std::mem::take(&mut app.helper_keys);
    let mut open_browser = false;
    let mut clicked = None;
    let stoppable = paint_members(
        app,
        ui,
        session,
        (root, &mut selected, &mut open_browser),
        &mut clicked,
    );
    app.helper_keys = selected;
    if open_browser {
        app.nav = Nav::Browser;
    }
    if stoppable {
        draw_stop(app, ui, session);
    }
    clicked
}

fn paint_members(
    app: &SweepLoomApp,
    ui: &mut egui::Ui,
    session: &LiveSession,
    (root, selected, open_browser): (
        Option<ProcessKey>,
        &mut std::collections::HashSet<ProcessKey>,
        &mut bool,
    ),
    clicked: &mut Option<ProcessKey>,
) -> bool {
    let Some(snapshot) = &app.snapshot else {
        return false;
    };
    let index = super::session_lookup::ProcessIndex::new(&snapshot.processes);
    let mut members: Vec<&ProcessSnapshot> = session
        .processes
        .iter()
        .filter_map(|key| index.get(*key))
        .collect();
    if members.is_empty() {
        return false;
    }
    members.sort_by_key(|process| std::cmp::Reverse(process.rss_bytes));
    let browser = session.kind == SessionKind::Browser;
    let hint = if browser {
        "Tabs are not OS processes. Discard stale tabs on Browser; this tree stays Keep."
    } else {
        "Largest resident memory first. Shared pages are counted in each process. Check a helper to stop it without ending the session. Root is the session itself."
    };
    crate::widgets::row(ui, 24.0, |ui| {
        ui.label(RichText::new(format!("Member processes · {}", members.len())).strong());
        crate::widgets::info_mark(ui, hint);
        if browser {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pointer(ui.button("Open Browser")).clicked() {
                    *open_browser = true;
                }
            });
        }
    });
    ui.add_space(crate::theme::SM);
    // What stays under the list: the stop button, or its confirmation.
    let below = if browser || selected.is_empty() {
        0.0
    } else if app.confirm_helpers {
        72.0
    } else {
        36.0
    };
    let height = (ui.available_height() - below).max(60.0);
    if browser {
        paint_browser_lines(ui, session.id.0, &members, height, clicked);
        return false;
    }
    paint_member_list(
        ui,
        (session.id.0, height),
        &members,
        (root, selected),
        clicked,
    );
    true
}

/// Browser trees list their processes as plain lines: tabs are not processes.
fn paint_browser_lines(
    ui: &mut egui::Ui,
    session_id: u64,
    members: &[&ProcessSnapshot],
    height: f32,
    clicked: &mut Option<ProcessKey>,
) {
    let cores = crate::widgets::logical_cores(ui.ctx());
    egui::ScrollArea::vertical()
        .id_salt(("session-browser-lines", session_id))
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, 22.0, members.len(), |ui, range| {
            for process in &members[range] {
                let text = format!(
                    "{}  pid {}  {}  {}",
                    process.name,
                    process.pid,
                    format_bytes(process.rss_bytes),
                    crate::format::cpu_percent_label(process.cpu_percent, cores)
                );
                let line = pointer(ui.add(egui::Label::new(text).sense(egui::Sense::click())))
                    .on_hover_text(crate::format::cpu_hover(process.cpu_percent, cores));
                if line.clicked() {
                    *clicked = Some(process.key);
                }
            }
        });
}

/// One row of a member: 44 pt, with 4 pt between rows.
const ROW: f32 = 44.0;

fn paint_member_list(
    ui: &mut egui::Ui,
    (session_id, height): (u64, f32),
    members: &[&ProcessSnapshot],
    (root, selected): (
        Option<ProcessKey>,
        &mut std::collections::HashSet<ProcessKey>,
    ),
    clicked: &mut Option<ProcessKey>,
) {
    ui.spacing_mut().item_spacing.y = 4.0;
    egui::ScrollArea::vertical()
        .id_salt(("session-members", session_id))
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, ROW, members.len(), |ui, range| {
            for index in range {
                draw_member_row(ui, members[index], root, selected, clicked);
            }
        });
}
fn draw_member_row(
    ui: &mut egui::Ui,
    process: &ProcessSnapshot,
    root: Option<ProcessKey>,
    selected: &mut std::collections::HashSet<ProcessKey>,
    clicked: &mut Option<ProcessKey>,
) {
    let blocked = process.safety_class == ProcessSafetyClass::SystemCritical;
    let mut on = selected.contains(&process.key);
    let role = member_role(process, root);
    let identity = sweeploom_session::node_identity(process);
    let title = identity
        .as_ref()
        .map(|id| format!("Node · {}", id.workload))
        .unwrap_or_else(|| process.name.clone());
    let cores = crate::widgets::logical_cores(ui.ctx());
    // The row opens the member; the checkbox inside keeps its own clicks.
    let row = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
        crate::widgets::panel_frame(ui)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if crate::widgets::check_enabled(ui, &mut on, !blocked).changed() {
                        if on {
                            selected.insert(process.key);
                        } else {
                            selected.remove(&process.key);
                        }
                    }
                    ui.label(RichText::new(title).strong());
                    let tone = if role == "root" {
                        crate::theme::Tone::Info
                    } else {
                        crate::theme::Tone::Muted
                    };
                    crate::widgets::pill(ui, role, tone);
                    ui.label(
                        RichText::new(format!(
                            "PID {} · {} · {}",
                            process.pid,
                            format_bytes(process.rss_bytes),
                            crate::format::cpu_percent_label(process.cpu_percent, cores),
                        ))
                        .size(12.5)
                        .color(crate::theme::muted(ui)),
                    );
                });
            });
    });
    let response = pointer(row.response).on_hover_text(member_tip(process, &identity, cores));
    if response.hovered() {
        ui.painter().rect_stroke(
            response.rect,
            8.0,
            egui::Stroke::new(1.0_f32, crate::theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        *clicked = Some(process.key);
    }
}
fn member_tip(
    process: &ProcessSnapshot,
    identity: &Option<sweeploom_session::NodeIdentity>,
    cores: usize,
) -> String {
    let mut lines = vec![
        format!(
            "PID {} · parent {} · up {}",
            process.pid,
            process
                .parent
                .map(|key| key.pid.to_string())
                .unwrap_or_else(|| "?".into()),
            super::session_label::duration(process.runtime)
        ),
        crate::format::cpu_hover(process.cpu_percent, cores),
    ];
    if let Some(script) = identity.as_ref().and_then(|id| id.entrypoint.as_ref()) {
        lines.push(format!("Script: {}", crate::format::short_path(script)));
    }
    if let Some(exe) = &process.exe {
        lines.push(format!("Executable: {}", crate::format::short_path(exe)));
    }
    if let Some(cwd) = &process.cwd {
        lines.push(format!(
            "Working directory: {}",
            crate::format::short_path(cwd)
        ));
    }
    let command = process.command.join(" ");
    if !command.is_empty() {
        lines.push(format!("Command: {command}"));
    }
    lines.join("\n")
}

fn member_role(process: &ProcessSnapshot, root: Option<ProcessKey>) -> &'static str {
    if Some(process.key) == root {
        return "root";
    }
    classify_process(process)
        .map(|item| item.kind.label())
        .unwrap_or("helper")
}

fn draw_stop(app: &mut SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) {
    let keys: Vec<ProcessKey> = session
        .processes
        .iter()
        .copied()
        .filter(|key| app.helper_keys.contains(key))
        .collect();
    if keys.is_empty() {
        app.confirm_helpers = false;
        return;
    }
    if !app.confirm_helpers {
        if crate::widgets::danger_button(ui, "Stop selected processes…", true).clicked() {
            app.confirm_helpers = true;
            app.confirm_terminate = false;
        }
        return;
    }
    ui.label(format!(
        "Stop {} selected process(es) in {}? The rest of the session stays running.",
        keys.len(),
        session.label()
    ));
    ui.horizontal(|ui| {
        if pointer(ui.button("Cancel")).clicked() {
            app.confirm_helpers = false;
        }
        if crate::widgets::apply_button(ui, "Stop gracefully").clicked() {
            super::session_actions::apply_stop(app, &keys, false);
            app.helper_keys.clear();
            app.confirm_helpers = false;
        }
    });
}
