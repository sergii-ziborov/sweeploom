//! Stop bar for checked browser helper trees. The tree detail is in the Inspector.

use sweeploom_core::{ProcessKey, SessionId};

use crate::app::SweepLoomApp;
use crate::widgets::pointer;

use super::browser_trees::TreeRow;

pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut eframe::egui::Ui, rows: &[TreeRow]) {
    draw_stop(app, ui, rows);
    let _ = super::session_actions::draw_force(app, ui);
}

fn draw_stop(app: &mut SweepLoomApp, ui: &mut eframe::egui::Ui, rows: &[TreeRow]) {
    let chosen: Vec<SessionId> = rows
        .iter()
        .filter(|row| row.stoppable && app.browser.tree_ids.contains(&row.id))
        .map(|row| row.id)
        .collect();
    if chosen.is_empty() {
        app.browser.confirm_helpers = false;
        ui.add_space(crate::theme::SM);
        crate::widgets::caption(
            ui,
            "Check Renderer / Content / Utility / Extension rows to stop them. GPU and the Browser process stay.",
        );
        return;
    }
    if !app.browser.confirm_helpers {
        let mut button = pointer(ui.button(format!("Stop {} helper tree(s)…", chosen.len())));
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
    ui.label("Edge/Chrome itself stays. Those helpers unload; tabs they served may reload.");
    ui.horizontal(|ui| {
        if pointer(ui.button("Cancel")).clicked() {
            app.browser.confirm_helpers = false;
        }
        if pointer(ui.button("Stop gracefully")).clicked() {
            stop_helpers(app, &chosen);
        }
    });
}

/// Open the question. It is asked against what runs now, so a rewound click
/// goes back to live first.
pub(super) fn ask(app: &mut SweepLoomApp) {
    crate::rewind::resume(app);
    app.browser.confirm_helpers = true;
}

fn stop_helpers(app: &mut SweepLoomApp, ids: &[SessionId]) {
    let keys: Vec<ProcessKey> = app
        .sessions
        .iter()
        .filter(|session| ids.contains(&session.id))
        .flat_map(|session| session.processes.iter().copied())
        .collect();
    super::session_actions::apply_stop(app, &keys, false);
    app.browser.tree_ids.clear();
    app.browser.confirm_helpers = false;
}
