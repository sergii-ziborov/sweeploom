//! Tabs part of the session Inspector: open tab titles of a browser and the
//! window titles of a browser or an app. Titles only: no page content, URLs,
//! cookies or history are read.

use eframe::egui::{self, RichText};
use sweeploom_core::{LiveSession, SessionKind};
use sweeploom_session::{RoleKind, process_role};
use sweeploom_tabs::{OpenTab, OpenWindow, Request, Titles};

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

/// Tab name of the segment: tabs for a browser, windows for an app.
pub(super) fn label(session: &LiveSession) -> &'static str {
    if session.kind == SessionKind::Browser {
        "Tabs"
    } else {
        "Windows"
    }
}

/// Processes to ask about: every member's windows, and the tab strips of the
/// browser's own processes.
fn request(app: &SweepLoomApp, session: &LiveSession) -> Request {
    let mut request = Request::default();
    let Some(snapshot) = &app.snapshot else {
        return request;
    };
    let index = ProcessIndex::new(&snapshot.processes);
    for process in session.processes.iter().filter_map(|key| index.get(*key)) {
        request.window_pids.push(process.pid);
        if process_role(process).is_some_and(|role| role.kind == RoleKind::Browser) {
            request.tab_pids.push(process.pid);
        }
    }
    request.window_pids.sort_unstable();
    request.tab_pids.sort_unstable();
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
            "Window and tab titles are not recorded. Back to live to read them.",
        );
        return;
    }
    let browser = session.kind == SessionKind::Browser;
    let request = request(app, session);
    app.inspect.titles.want(ui.ctx(), request);
    ui.ctx().request_repaint_after(crate::open_titles::REFRESH);
    let note = if browser {
        "Titles only. No page content, URLs, cookies or history are read."
    } else {
        "Window titles only. This app's content is not read."
    };
    widgets::row(ui, 20.0, |ui| {
        widgets::caption(ui, note);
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
        .show(ui, |ui| {
            body(ui, titles, browser, app.inspect.titles.loading())
        });
}

fn body(ui: &mut egui::Ui, titles: &Titles, browser: bool, loading: bool) {
    ui.spacing_mut().item_spacing.y = 2.0;
    if browser {
        tabs_section(ui, titles, loading);
    }
    ui.add_space(theme::SM);
    windows_section(ui, &titles.windows);
}

fn heading(ui: &mut egui::Ui, text: String) {
    ui.add_space(theme::XS);
    ui.label(RichText::new(text).strong());
    ui.add_space(2.0);
}

fn tabs_section(ui: &mut egui::Ui, titles: &Titles, loading: bool) {
    heading(ui, format!("Open tabs \u{b7} {}", titles.tabs.len()));
    if titles.timed_out {
        widgets::caption(
            ui,
            "The browser did not answer in time. Showing the last tabs. Its window titles are hidden until it answers.",
        );
    }
    if titles.tabs.is_empty() && !loading {
        let why = if titles.unreadable > 0 {
            "No tab strip could be read. A busy browser, or one that hides its tab strip, does not answer."
        } else {
            "No tab strip found. Browser windows may be minimized to the tray, or all private."
        };
        widgets::caption(ui, why);
        return;
    }
    let windows: Vec<usize> = {
        let mut seen: Vec<usize> = Vec::new();
        for tab in &titles.tabs {
            if !seen.contains(&tab.window) {
                seen.push(tab.window);
            }
        }
        seen
    };
    for (number, window) in windows.iter().enumerate() {
        let tabs: Vec<&OpenTab> = titles
            .tabs
            .iter()
            .filter(|tab| tab.window == *window)
            .collect();
        if windows.len() > 1 {
            let text = format!("Window {} \u{b7} {} tabs", number + 1, tabs.len());
            ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
        }
        for tab in tabs {
            tab_row(ui, tab);
        }
    }
    ui.add_space(theme::XS);
    widgets::caption(
        ui,
        "Renderer processes are not matched to tabs: their command line does not name a site.",
    );
}

fn tab_row(ui: &mut egui::Ui, tab: &OpenTab) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (dot, response) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        let color = if tab.active {
            theme::accent()
        } else {
            theme::muted(ui).gamma_multiply(0.5)
        };
        ui.painter().circle_filled(dot.center(), 4.0, color);
        if tab.active {
            response.on_hover_text("Showing in its window");
        }
        let mut text = RichText::new(&tab.title);
        if tab.active {
            text = text.strong();
        }
        ui.add(egui::Label::new(text).truncate().selectable(false))
            .on_hover_text(&tab.title);
    });
}

fn windows_section(ui: &mut egui::Ui, windows: &[OpenWindow]) {
    heading(ui, format!("Windows \u{b7} {}", windows.len()));
    if windows.is_empty() {
        widgets::caption(ui, "No visible window. The app may be in the tray.");
        return;
    }
    for window in windows {
        let text = if window.private {
            RichText::new("Private window (title and tabs hidden)").color(theme::muted(ui))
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
