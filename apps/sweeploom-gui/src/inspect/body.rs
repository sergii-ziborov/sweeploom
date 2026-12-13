//! Body of each modal tab: Overview (process, session, ended), Network and Disk.

use eframe::egui::{self, Align, Layout, Rect, UiBuilder, vec2};

use super::modal::{PAD, hairline};
use super::scope::{self, State};
use super::{Action, InspectTab, Open, Scope, Subject, disk, ghost, overview_process, view};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;
use crate::widgets::fit;

#[cfg(test)]
#[path = "body_tests.rs"]
mod layout;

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
            fit::fixed(&mut child, inner, vec2(0.0, 0.0), SESSION_AT, |ui, tier| {
                disk::draw(ui, &view, tier, actions);
            });
        }
    }
}

/// Identity of the fallback scroll area: only used below the designed minimum.
fn salt(open: &Open) -> (&'static str, u64, Subject, InspectTab, Scope) {
    (
        "inspect-body",
        open.serial,
        open.subject,
        open.tab,
        open.scope,
    )
}

/// Body heights the tiers switch at, on the room the Overview body is drawn in.
/// They follow the spec's thresholds on the modal body (560 and 420).
const SESSION_AT: [f32; 2] = [520.0, 380.0];
const PROCESS_AT: [f32; 2] = [478.0, 338.0];
/// The session Overview needs no footer: the smallest inner height is 376.
const SESSION_MIN: f32 = 376.0;

fn overview(
    ui: &mut egui::Ui,
    inner: Rect,
    app: &mut SweepLoomApp,
    open: &mut Open,
    state: State,
    actions: &mut Vec<Action>,
) {
    if let (Subject::Session(id), Scope::All) = (open.subject, open.scope) {
        let salt = salt(open);
        let last = open.last.as_ref().and_then(|last| last.session.clone());
        fit::fixed_scrolled(ui, salt, inner, SESSION_MIN, SESSION_AT, |ui, tier| {
            if state == State::Running {
                if let Some(key) = crate::screens::draw_session_overview(app, ui, id, tier) {
                    actions.push(Action::Scope(Scope::One(key)));
                }
                return;
            }
            if state == State::Absent {
                super::rewind_view::draw_absent(ui, app, open, actions);
                return;
            }
            gone_banner(ui, state);
            if let Some(session) = &last {
                crate::screens::draw_session_frozen(ui, session);
            }
        });
        return;
    }
    let Some(process) = scope::shown_process(open, app) else {
        if state == State::Absent {
            super::rewind_view::draw_absent(ui, app, open, actions);
        } else {
            ended_overview(ui, app, open);
        }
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
    let rect = Rect::from_min_size(inner.min, vec2(inner.width(), room));
    let salt = salt(open);
    fit::fixed_scrolled(
        ui,
        salt,
        rect,
        overview_process::MIN_ROOM,
        PROCESS_AT,
        |ui, tier| overview_process::draw_body(ui, &pv, tier, actions),
    );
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
    ghost::draw_body(ui, ghost, (&cpu, &ram), crate::rewind::view_now(app));
}
