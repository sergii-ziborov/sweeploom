//! Body of each modal tab: Overview (process, session, ended), Network and Disk.

use eframe::egui::{self, Align, Layout, Rect, UiBuilder, vec2};

use super::modal::{PAD, hairline};
use super::scope::{self, State};
use super::{Action, InspectTab, Open, Scope, Subject, disk, ghost, overview_process, view};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;

pub(super) fn body_for(
    ui: &mut egui::Ui,
    body: Rect,
    app: &mut SweepLoomApp,
    open: &mut Open,
    state: State,
    actions: &mut Vec<Action>,
) {
    let inner = body.shrink(PAD);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(body);
    child.spacing_mut().item_spacing = vec2(8.0, 8.0);
    match open.tab {
        InspectTab::Overview => overview(&mut child, inner, app, open, state, actions),
        InspectTab::Network => {
            let keys = scope::keys(open, app);
            actions.extend(crate::netview::modal_tab(
                app,
                &mut child,
                &mut open.net,
                &keys,
            ));
        }
        InspectTab::Disk => {
            if let State::Gone(since) = state {
                let text = format!(
                    "Exited {} ago. Showing the last sample.",
                    super::facts::age(since)
                );
                super::parts::banner(&mut child, theme::Tone::Caution, &text);
            }
            let view = disk::build(app, open, state);
            disk::draw(&mut child, &view, actions);
        }
    }
}

fn scroll_area(open: &Open) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt((
            "inspect-body",
            open.serial,
            open.subject,
            open.tab,
            open.scope,
        ))
        .auto_shrink([false, false])
}

fn overview(
    ui: &mut egui::Ui,
    inner: Rect,
    app: &mut SweepLoomApp,
    open: &mut Open,
    state: State,
    actions: &mut Vec<Action>,
) {
    if let (Subject::Session(id), Scope::All) = (open.subject, open.scope) {
        let area = scroll_area(open);
        #[cfg(debug_assertions)]
        let area = match crate::chrome::shots::scroll(ui.ctx()) {
            Some(offset) => area.vertical_scroll_offset(offset),
            None => area,
        };
        area.show(ui, |ui| {
            if state == State::Running {
                if let Some(key) = crate::screens::draw_session_overview(app, ui, id) {
                    actions.push(Action::Scope(Scope::One(key)));
                }
                return;
            }
            gone_banner(ui, state);
            if let Some(session) = open.last.as_ref().and_then(|last| last.session.as_ref()) {
                crate::screens::draw_session_frozen(ui, session);
            }
        });
        return;
    }
    let Some(process) = scope::shown_process(open, app) else {
        ended_overview(ui, app, open);
        return;
    };
    let pv = view::process_view(app, open, process, state);
    let footer = Rect::from_min_max(
        egui::pos2(
            inner.left() - PAD,
            inner.bottom() + PAD - overview_process::FOOTER_HEIGHT,
        ),
        egui::pos2(inner.right() + PAD, inner.bottom() + PAD),
    );
    let room = (footer.top() - inner.top() - PAD / 2.0).max(80.0);
    scroll_area(open).max_height(room).show(ui, |ui| {
        overview_process::draw_body(ui, &pv, actions);
    });
    hairline(
        ui,
        Rect::from_min_max(footer.min, egui::pos2(footer.right(), footer.top() + 1.0)),
    );
    let mut strip = ui.new_child(
        UiBuilder::new()
            .max_rect(footer.shrink2(vec2(PAD, 0.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    strip.set_clip_rect(footer);
    overview_process::draw_footer(&mut strip, &pv, actions);
}

/// Banner for a subject that left the sample.
fn gone_banner(ui: &mut egui::Ui, state: State) {
    let text = match state {
        State::Gone(since) => format!(
            "Exited {} ago. Showing the last sample.",
            super::facts::age(since)
        ),
        _ => "This session is not running.".to_owned(),
    };
    super::parts::banner(ui, theme::Tone::Caution, &text);
    ui.add_space(theme::MD);
}

/// A process that ended before the modal opened: the facts SweepLoom kept.
fn ended_overview(ui: &mut egui::Ui, app: &SweepLoomApp, open: &Open) {
    let Some(ghost) = &open.ghost else {
        widgets::caption(ui, "This process is not in the latest sample.");
        return;
    };
    let (cpu, ram) = scope::target(open)
        .map(|key| view::traces(app, key))
        .unwrap_or_default();
    scroll_area(open).show(ui, |ui| ghost::draw_body(ui, ghost, &cpu, &ram));
}
