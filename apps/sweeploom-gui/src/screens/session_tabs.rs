//! Window titles in the session Inspector. Titles only: no page content, URLs,
//! cookies or history are read.

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, SessionKind};
use sweeploom_session::{RoleKind, process_role};
use sweeploom_tabs::{OpenWindow, Request, Titles};

use super::session_lookup::ProcessIndex;
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;

/// Whether the session has windows to list: a browser, or an app whose main
/// process has a role.
pub(super) fn applies(app: &SweepLoomApp, session: &LiveSession) -> bool {
    if session.kind == SessionKind::Browser {
        return true;
    }
    let Some(snapshot) = &app.snapshot else {
        return false;
    };
    let index = ProcessIndex::new(&snapshot.processes);
    session
        .processes
        .first()
        .and_then(|key| index.get(*key))
        .and_then(process_role)
        .is_some_and(|role| matches!(role.kind, RoleKind::Browser | RoleKind::Main))
}

/// Name of the Inspector segment.
pub(super) fn label(_session: &LiveSession) -> &'static str {
    "Windows"
}

/// Processes whose visible windows should be read.
fn request(app: &SweepLoomApp, session: &LiveSession) -> Request {
    let mut request = Request::default();
    let Some(snapshot) = &app.snapshot else {
        return request;
    };
    let index = ProcessIndex::new(&snapshot.processes);
    for process in session.processes.iter().filter_map(|key| index.get(*key)) {
        request.window_pids.push(process.pid);
    }
    request.window_pids.sort_unstable();
    request
}

/// Draw the part into the space left.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) {
    let support = sweeploom_tabs::support();
    if !support.windows {
        widgets::caption(ui, support.reason);
        return;
    }
    if app.rewind.is_rewound() {
        // Titles are read from the desktop as it is now, and pids of a past moment may be reused.
        widgets::caption(
            ui,
            "Window titles are not recorded. Back to live to read them.",
        );
        return;
    }
    let request = request(app, session);
    if let Some(delay) = app.inspect.titles.want(ui.ctx(), request) {
        ui.ctx().request_repaint_after(delay);
    }
    widgets::row(ui, 20.0, |ui| {
        widgets::caption(ui, "Window titles only. This app's content is not read.");
    });
    ui.add_space(theme::SM);
    let Some(titles) = app.inspect.titles.latest() else {
        widgets::caption(ui, "Reading titles\u{2026}");
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt(("session-tabs", session.id.0))
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| body(ui, titles));
}

fn body(ui: &mut egui::Ui, titles: &Titles) {
    ui.spacing_mut().item_spacing.y = 2.0;
    windows_section(ui, &titles.windows);
}

fn heading(ui: &mut egui::Ui, text: String) {
    ui.add_space(theme::XS);
    ui.label(RichText::new(text).strong());
    ui.add_space(2.0);
}

fn windows_section(ui: &mut egui::Ui, windows: &[OpenWindow]) {
    heading(ui, format!("Windows \u{b7} {}", windows.len()));
    if windows.is_empty() {
        widgets::caption(ui, "No visible window. The app may be in the tray.");
        return;
    }
    for window in windows {
        let text = if window.private {
            RichText::new("Private window (title hidden)").color(theme::muted(ui))
        } else {
            RichText::new(&window.title)
        };
        ui.add(egui::Label::new(text).truncate().selectable(false))
            .on_hover_text(if window.private {
                "SweepLoom does not show private browsing windows."
            } else {
                &window.title
            });
    }
}
