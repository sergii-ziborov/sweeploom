//! Details of the selected port: the exposure verdict with its reasons, the
//! facts, the Watch link and the actions.

use std::net::SocketAddr;
use std::time::SystemTime;

use eframe::egui::{self, RichText, Ui};
use sweeploom_core::NetProto;

use super::actions::{Action, HELPER_TIP, Refusal};
use super::detail_facts::{self, Shape};
use super::row::Row;
use super::table::exposure_tone;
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
    /// The state in a few words, for the narrow band.
    pub(super) fn short(&self) -> String {
        match self {
            Self::Alert(_, title) => title.clone(),
            Self::RuleOff => format!("{RULE} is off"),
            Self::LocalPort => "Not watched: local only".to_owned(),
            Self::UdpPort => "Not watched: UDP".to_owned(),
            Self::Quiet => "Watched, no alert".to_owned(),
        }
    }

    pub(super) fn text(&self) -> String {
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
    /// The table shows a past moment: the firewall rules are still today's.
    pub rewound: bool,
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

/// [`copy_text`] with the moment it was copied at, when the table shows a past one.
pub(super) fn copy_text_at(row: &Row, suffix: Option<&str>) -> String {
    let text = copy_text(row);
    match suffix {
        Some(suffix) => format!("{text}\n{suffix}"),
        None => text,
    }
}

/// Draw the pane in `shape`.
pub(super) fn draw(ui: &mut Ui, facts: &Facts, shape: Shape) -> Option<Event> {
    title(ui, facts.row);
    ui.add_space(6.0);
    let mut event = actions(ui, facts, shape);
    if let Some(note) = facts.note {
        ui.add_space(4.0);
        widgets::action_note(ui, Some(note));
    }
    ui.add_space(if shape == Shape::Roomy { 8.0 } else { 6.0 });
    if let Some(found) = detail_facts::body(ui, facts, shape) {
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

fn actions(ui: &mut Ui, facts: &Facts, shape: Shape) -> Option<Event> {
    let mut event = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if shape == Shape::Strip {
            // The band is short: smaller buttons, so they share one row.
            ui.spacing_mut().button_padding = egui::vec2(8.0, 2.0);
            ui.spacing_mut().interact_size.y = 24.0;
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(12.5));
        }
        if widgets::button(ui, Action::Inspect.label(), true).clicked() {
            event = Some(Event::Inspect);
        }
        if widgets::button(ui, Action::Copy.label(), true).clicked() {
            event = Some(Event::Copy);
        }
        if !crate::edition::STORE {
            let allowed = facts.stop.is_ok();
            let stop = widgets::danger_button(ui, Action::StopProcess.label(), allowed);
            let stop = if facts.rewound && allowed {
                stop.on_hover_text(
                    "Acts on the process as it is now. SweepLoom goes back to live first.",
                )
            } else {
                stop
            };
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
    // The band has no room for the caption: the disabled button says it on hover.
    if let (Err(refusal), false) = (&facts.stop, shape == Shape::Strip) {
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

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
