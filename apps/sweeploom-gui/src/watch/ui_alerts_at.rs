//! The Alerts tab while the timeline shows a past moment: the list holds only
//! the alerts that had fired by then, and says how many came later.

use std::time::SystemTime;

use eframe::egui::{Align, Layout, RichText, Ui, Vec2};

use super::types::Alert;
use super::ui_alerts::visible;
use super::ui_detail::{self, Env};
use super::ui_state::Act;
use crate::app::SweepLoomApp;
use crate::rewind;
use crate::theme;
use crate::widgets;

/// `order` without the alerts that fired after the shown moment.
pub(super) fn existed(app: &SweepLoomApp, alerts: &[Alert], order: Vec<usize>) -> Vec<usize> {
    order
        .into_iter()
        .filter(|at| rewind::alert_visible(app, alerts[*at].first_seen))
        .collect()
}

/// How many alerts the filters let through that fired after the shown moment.
pub(super) fn newer(app: &SweepLoomApp) -> usize {
    if !app.rewind.is_rewound() {
        return 0;
    }
    let alerts = app.watch.alerts();
    (visible(alerts, &app.watch.ui).into_iter())
        .filter(|at| !rewind::alert_visible(app, alerts[*at].first_seen))
        .count()
}

/// "2 newer alerts", "1 newer alert", "No newer alerts".
pub(super) fn newer_text(newer: usize) -> String {
    match newer {
        0 => "No newer alerts".to_owned(),
        1 => "1 newer alert".to_owned(),
        n => format!("{n} newer alerts"),
    }
}

/// The line above the list while rewound: how many alerts came later, a way back
/// and the note that the counts above are current. True when Back to live was clicked.
pub(super) fn chip(ui: &mut Ui, app: &SweepLoomApp, newer: usize) -> bool {
    let Some(at) = rewind::shown_at(app) else {
        return false;
    };
    let mut back = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        let text = format!("{} \u{00b7} as of {}", newer_text(newer), rewind::hms(at));
        let tone = theme::tone(ui, theme::Tone::Caution);
        ui.label(RichText::new(text).size(12.5).color(tone));
        back = widgets::link_chip(ui, "Back to live").clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::caption(ui, "Counts above are current (so far)");
        });
    });
    ui.add_space(theme::XS);
    back
}

/// The list's empty state: nothing at all, nothing that matches the filters, or
/// (while rewound) nothing yet at the shown moment.
pub(super) fn empty(ui: &mut Ui, any: bool, newer: usize) -> Option<Act> {
    let mut act = None;
    widgets::card(ui, |ui| {
        ui.add_space(theme::SM);
        if newer > 0 {
            let (what, it) = match newer {
                1 => ("1 alert fired later.".to_owned(), "it"),
                n => (format!("{n} alerts fired later."), "them"),
            };
            ui.label(
                RichText::new("No alerts at this moment")
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(theme::XS);
            widgets::caption(ui, format!("{what} Go back to live to see {it}."));
        } else if any {
            ui.label(
                RichText::new("No alerts match these filters")
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(theme::XS);
            widgets::caption(ui, "Change the severity, the kind or the search above.");
        } else {
            ui.label(RichText::new("No alerts").size(15.5).strong());
            ui.add_space(theme::XS);
            widgets::caption(
                ui,
                "Watch checks traffic, apps and sensitive files while SweepLoom is open. \
                 No alert does not mean safe.",
            );
            ui.add_space(theme::SM);
            if widgets::pointer(ui.link("See what Watch can see \u{203a}")).clicked() {
                act = Some(Act::Rules);
            }
        }
        ui.add_space(theme::SM);
    });
    act
}

/// The detail pane. An alert that fired after the shown moment gets a note with
/// the time it fired and a way there instead of its facts; `jump` is set to
/// that time when the way is taken.
pub(super) fn detail(
    ui: &mut Ui,
    alert: &Alert,
    env: &Env,
    size: Vec2,
    late: bool,
    jump: &mut Option<SystemTime>,
) -> Option<Act> {
    if !late {
        return ui_detail::show(ui, alert, env, size);
    }
    let (act, clicked) = ui_detail::late(ui, alert, env, size);
    if clicked {
        *jump = Some(alert.first_seen);
    }
    act
}
