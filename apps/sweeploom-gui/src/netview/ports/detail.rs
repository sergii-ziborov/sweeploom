//! Details of the selected port: the exposure verdict with its reasons, the
//! facts, the Watch link and the actions.

use std::net::SocketAddr;
use std::time::SystemTime;

use eframe::egui::{self, RichText, Ui};
use sweeploom_core::NetProto;

use super::actions::{Action, HELPER_TIP, Refusal};
use super::row::Row;
use super::table::exposure_tone;
use crate::netview::fmt;
use crate::theme;
use crate::watch::{AlertBrief, AlertId};
use crate::widgets;

/// The Watch rule behind the link.
pub(super) const RULE: &str = "net.listen_any";

/// How Watch relates to a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum WatchState {
    /// There is an open alert about it.
    Alert(AlertId, String),
    /// The rule is switched off.
    RuleOff,
    /// The rule looks only at ports open to other computers.
    LocalPort,
    /// The rule looks only at TCP listeners.
    UdpPort,
    /// The rule is on and has found nothing.
    Quiet,
}

/// What Watch says about `row`: `alert` is the open `net.listen_any` alert for
/// it, `rule_on` whether the rule is switched on.
pub(super) fn watch_state(row: &Row, alert: Option<AlertBrief>, rule_on: bool) -> WatchState {
    if let Some(alert) = alert {
        return WatchState::Alert(alert.id, alert.title);
    }
    if row.proto() != NetProto::Tcp {
        WatchState::UdpPort
    } else if !rule_on {
        WatchState::RuleOff
    } else if row.scope() == sweeploom_network::Scope::Localhost {
        WatchState::LocalPort
    } else {
        WatchState::Quiet
    }
}

impl WatchState {
    fn text(&self) -> String {
        match self {
            Self::Alert(_, title) => title.clone(),
            Self::RuleOff => format!(
                "The rule {RULE} is switched off, so Watch will not raise an alert for this port."
            ),
            Self::LocalPort => {
                format!("Not watched: {RULE} only looks at ports open to other computers.")
            }
            Self::UdpPort => {
                format!("Not watched: {RULE} only looks at TCP listeners.")
            }
            Self::Quiet => format!("Watched by {RULE}. No alert for this port."),
        }
    }
}

/// What the pane needs besides the row.
pub(super) struct Facts<'a> {
    pub row: &'a Row,
    pub now: SystemTime,
    /// `None` in the App Store edition, which has no Watch.
    pub watch: Option<WatchState>,
    pub stop: Result<(), Refusal>,
    /// The elevated helper can be reached.
    pub helper: bool,
    pub note: Option<&'a str>,
}

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Inspect,
    Copy,
    Stop,
    Alert(AlertId),
    Rule,
    Elevated(Action),
}

/// `tcp 0.0.0.0:8080, [::]:8080 (node.exe, pid 4242)`, for pasting into a ticket.
pub(super) fn copy_text(row: &Row) -> String {
    let binds: Vec<String> = row
        .binds
        .iter()
        .map(|ip| SocketAddr::new(*ip, row.port()).to_string())
        .collect();
    format!(
        "{} {} ({}, pid {})",
        row.proto_label().to_lowercase(),
        binds.join(", "),
        row.process,
        row.pid
    )
}

/// Draw the pane.
pub(super) fn draw(ui: &mut Ui, facts: &Facts) -> Option<Event> {
    let row = facts.row;
    title(ui, row);
    ui.add_space(6.0);
    let mut event = actions(ui, facts);
    if let Some(note) = facts.note {
        ui.add_space(4.0);
        widgets::action_note(ui, Some(note));
    }
    ui.add_space(8.0);
    reasons(ui, row);
    ui.add_space(8.0);
    if let Some(found) = grid(ui, facts) {
        event = Some(found);
    }
    event
}

fn title(ui: &mut Ui, row: &Row) {
    ui.horizontal_wrapped(|ui| {
        let text = format!("{} {}", row.proto_label(), row.port());
        ui.label(RichText::new(text).size(15.0).strong());
        widgets::pill(ui, row.exposure().label(), exposure_tone(row.exposure()));
        if let Some(known) = row.known {
            ui.label(RichText::new(known).size(12.5).color(theme::muted(ui)));
        }
    });
}

fn actions(ui: &mut Ui, facts: &Facts) -> Option<Event> {
    let mut event = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if widgets::button(ui, Action::Inspect.label(), true).clicked() {
            event = Some(Event::Inspect);
        }
        if widgets::button(ui, Action::Copy.label(), true).clicked() {
            event = Some(Event::Copy);
        }
        if !crate::edition::STORE {
            let allowed = facts.stop.is_ok();
            let stop = widgets::danger_button(ui, Action::StopProcess.label(), allowed);
            if allowed && stop.clicked() {
                event = Some(Event::Stop);
            } else if let Err(refusal) = &facts.stop {
                stop.on_disabled_hover_text(refusal.text());
            }
        }
        for action in [
            Action::BlockPort,
            Action::StopService,
            Action::DisableService,
        ] {
            let usable = facts.helper && service_ok(action, facts.row);
            let button = widgets::button(ui, action.label(), usable);
            if usable && button.clicked() {
                event = Some(Event::Elevated(action));
            } else if !usable {
                button.on_disabled_hover_text(disabled_tip(action, facts));
            }
        }
    });
    if let Err(refusal) = &facts.stop {
        ui.add_space(4.0);
        widgets::caption(ui, format!("Stop process is off: {}", refusal.text()));
    }
    event
}

/// Service actions need a service to act on.
fn service_ok(action: Action, row: &Row) -> bool {
    action == Action::BlockPort || !row.services.is_empty()
}

fn disabled_tip(action: Action, facts: &Facts) -> String {
    if !facts.helper {
        HELPER_TIP.to_owned()
    } else if action != Action::BlockPort && facts.row.services.is_empty() {
        "This port is not owned by a Windows service.".to_owned()
    } else {
        HELPER_TIP.to_owned()
    }
}

fn reasons(ui: &mut Ui, row: &Row) {
    ui.label(
        RichText::new("Why this verdict")
            .size(12.5)
            .color(theme::muted(ui)),
    );
    for reason in &row.assessment.reasons {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("\u{2022}").color(theme::muted(ui)));
            ui.add(egui::Label::new(reason).wrap());
        });
    }
}

fn name(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
}

fn value(ui: &mut Ui, label: &str, text: &str) {
    name(ui, label);
    ui.add(egui::Label::new(text).wrap());
    ui.end_row();
}

fn grid(ui: &mut Ui, facts: &Facts) -> Option<Event> {
    let row = facts.row;
    let mut event = None;
    egui::Grid::new("ports-facts")
        .num_columns(2)
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            name(ui, "Process");
            let label = format!("{} \u{00b7} pid {}", row.shown, row.pid);
            if widgets::pointer(ui.link(label)).clicked() {
                event = Some(Event::Inspect);
            }
            ui.end_row();
            value(
                ui,
                "Bound to",
                &format!("{} ({})", row.bind_text(), row.scope().label()),
            );
            value(ui, "Firewall", &row.verdict.explain());
            value(
                ui,
                "Service",
                row.known.unwrap_or("No well-known service for this port"),
            );
            value(ui, "First seen", &first_line(row, facts.now));
            value(ui, "Connections", &row.connections.to_string());
            if let Some(exe) = &row.exe {
                value(ui, "Program", &exe.display().to_string());
            }
            if let Some(state) = &facts.watch {
                event = watch_row(ui, state).or(event.take());
            }
        });
    event
}

fn first_line(row: &Row, now: SystemTime) -> String {
    let age = fmt::age(fmt::since(row.first_seen, now));
    if row.preexisting {
        format!("\u{2264} {age} ago (open before SweepLoom started watching)")
    } else {
        format!("{age} ago")
    }
}

fn watch_row(ui: &mut Ui, state: &WatchState) -> Option<Event> {
    let mut event = None;
    name(ui, "Watch");
    ui.vertical(|ui| {
        ui.add(egui::Label::new(state.text()).wrap());
        let (label, found) = match state {
            WatchState::Alert(id, _) => ("Open the alert", Event::Alert(*id)),
            _ => ("Open the rule", Event::Rule),
        };
        if widgets::pointer(ui.link(label)).clicked() {
            event = Some(found);
        }
    });
    ui.end_row();
    event
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
