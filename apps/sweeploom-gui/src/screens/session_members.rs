//! Member processes of a logical session. Helpers can be stopped without the root.

use std::collections::HashSet;

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, ProcessKey, SessionKind};

use super::session_lookup::ProcessIndex;
use super::session_members_table as table;
use super::session_roles;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::widgets::pointer;

/// Member table with the role bar above it. Returns the member whose row was
/// clicked.
pub fn draw(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    session: &LiveSession,
) -> Option<ProcessKey> {
    let mut selected = std::mem::take(&mut app.helper_keys);
    let mut open_browser = false;
    let mut clicked = None;
    let stoppable = paint_members(
        app,
        ui,
        session,
        (&mut selected, &mut open_browser),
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

/// Below this height the legend goes and the bar stays.
const COMPACT_HEIGHT: f32 = 235.0;

fn paint_members(
    app: &SweepLoomApp,
    ui: &mut egui::Ui,
    session: &LiveSession,
    (selected, open_browser): (&mut HashSet<ProcessKey>, &mut bool),
    clicked: &mut Option<ProcessKey>,
) -> bool {
    let Some(snapshot) = &app.snapshot else {
        return false;
    };
    let index = ProcessIndex::new(&snapshot.processes);
    let members = session_roles::members(session, &index);
    if members.is_empty() {
        return false;
    }
    let browser = session.kind == SessionKind::Browser;
    let hint = if browser {
        "Tabs are not OS processes. Discard stale tabs on Browser; this tree stays Keep. \
         Roles come from each process's command line."
    } else {
        "Shared pages are counted in each process. Check a helper to stop it without ending the session. \
         Roles come from each process's command line; the root is the session itself."
    };
    crate::widgets::row(ui, 24.0, |ui| {
        let title = format!("Member processes \u{b7} {}", members.len());
        ui.label(RichText::new(title).strong());
        crate::widgets::info_mark(ui, hint);
        if browser {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pointer(ui.button("Open Browser")).clicked() {
                    *open_browser = true;
                }
            });
        }
    });
    let compact = ui.available_height() < COMPACT_HEIGHT;
    let gap = if compact {
        crate::theme::XS
    } else {
        crate::theme::SM
    };
    ui.add_space(gap);
    let groups = session_roles::groups(&members);
    session_roles::draw_bar(ui, &groups, compact);
    ui.add_space(gap);
    // What stays under the table: the stop button, or its confirmation.
    let reserve = if browser || selected.is_empty() {
        0.0
    } else if app.confirm_helpers {
        72.0
    } else {
        36.0
    };
    let input = table::Input {
        session_id: session.id.0,
        members: &members,
        groups: &groups,
        all: index.all(),
        reserve,
        locked: app.rewind.is_rewound(),
    };
    table::draw(ui, &input, (!browser).then_some(selected), clicked);
    !browser
}

/// Open the question. It is asked against what runs now, so a rewound click
/// goes back to live first.
pub(super) fn ask(app: &mut SweepLoomApp) {
    crate::rewind::resume(app);
    app.confirm_helpers = true;
    app.confirm_terminate = false;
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
        let mut button = crate::widgets::danger_button(ui, "Stop selected processes\u{2026}", true);
        if app.rewind.is_rewound() {
            button = button.on_hover_text(
                "Acts on the process as it is now. SweepLoom goes back to live first.",
            );
        }
        if button.clicked() {
            ask(app);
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
