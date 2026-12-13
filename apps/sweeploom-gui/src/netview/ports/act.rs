//! What the buttons of the Ports tab do, and the stop confirmation.
//!
//! The rows may come from a past moment (`present` false). Nothing that stops
//! a process or changes a rule runs from such a row: the click goes back to
//! live first and the user chooses again against what is open now.

use eframe::egui::Ui;
use sweeploom_network::{StopAccess, stop_access};

use super::PortsState;
use super::actions::{self, Action, ElevatedActions, NoHelper, Target};
use super::detail::{self, Event};
use super::row::Row;
use super::screen::Act;
use super::stop_dialog::{self, Info, Outcome};
use crate::netview::ctx::NetCtx;

/// Said when a click that acts was held back because the screen shows a past moment.
pub(super) const BACK_TO_LIVE: &str = "Back to live. Check the process and confirm again.";
/// Said when an elevated action was held back for the same reason.
pub(super) const CHOOSE_AGAIN: &str = "Back to live. Check the port and choose the action again.";

pub(super) fn stop_of(row: &Row, fake: bool) -> Result<(), actions::Refusal> {
    // Demo rows have no real process behind them.
    let access = if fake {
        StopAccess::Allowed
    } else {
        stop_access(row.pid)
    };
    actions::stop_check(
        &row.process,
        row.class,
        &row.services,
        row.pid,
        std::process::id(),
        access,
    )
}

pub(super) fn react(
    ui: &Ui,
    row: &Row,
    event: Event,
    state: &mut PortsState,
    ctx: &NetCtx,
) -> Option<Act> {
    let present = ctx.at.is_none();
    match event {
        Event::Inspect => Some(Act::Inspect(row.id.owner, row.port())),
        Event::Alert(id) => Some(Act::Alert(id)),
        Event::Rule => Some(Act::Rule),
        Event::Copy => {
            ui.ctx()
                .copy_text(detail::copy_text_at(row, ctx.copy_suffix()));
            state.note = Some("Copied.".to_owned());
            None
        }
        // A past row is only a pointer: back to live, then the live row decides.
        Event::Stop if !present => Some(Act::StopLive(row.id)),
        Event::Stop => {
            state.stop = Some(row.id);
            None
        }
        Event::Elevated(action) => {
            state.note = Some(elevated(action, row, present));
            (!present).then_some(Act::Resume)
        }
    }
}

/// Run an elevated action through the helper. Only reachable once a helper
/// reports itself ready; until then the buttons are disabled. Refuses from a
/// past moment.
pub(super) fn elevated(action: Action, row: &Row, present: bool) -> String {
    elevated_with(&NoHelper, action, row, present)
}

/// [elevated] through helper.
pub(super) fn elevated_with(
    helper: &dyn ElevatedActions,
    action: Action,
    row: &Row,
    present: bool,
) -> String {
    if !present {
        return CHOOSE_AGAIN.to_owned();
    }
    let target = Target {
        proto: row.proto(),
        port: row.port(),
        exe: row.exe.clone(),
        services: row.services.clone(),
    };
    let service = row.services.first().map_or("", String::as_str);
    let done = match action {
        Action::BlockPort => helper.block_port(&target),
        Action::StopService => helper.stop_service(service),
        Action::DisableService => helper.disable_service(service),
        _ => Err("Not an elevated action.".to_owned()),
    };
    done.unwrap_or_else(|text| text)
}

/// The stop confirmation, when one is open. Confirming from a past moment goes
/// back to live and stops nothing.
pub(super) fn dialog(ui: &Ui, state: &mut PortsState, all: &[Row], present: bool) -> Option<Act> {
    let id = state.stop?;
    let Some(row) = all.iter().find(|row| row.id == id) else {
        state.stop = None;
        return None;
    };
    let polite = sweeploom_platform::ProcessControlCapabilities::host().graceful_stop;
    let info = Info {
        name: row.process.clone(),
        pid: row.pid,
        ports: all
            .iter()
            .filter(|other| other.id.owner == id.owner)
            .map(port_line)
            .collect(),
        polite,
    };
    match stop_dialog::show(ui.ctx(), &info) {
        Outcome::Open => None,
        Outcome::Cancel => {
            state.stop = None;
            None
        }
        Outcome::Confirm => {
            state.stop = None;
            state.note = Some(stop(row, state.fake.is_some(), present));
            (!present).then_some(Act::Resume)
        }
    }
}

fn port_line(row: &Row) -> String {
    match row.known {
        Some(name) => format!("{} {} \u{00b7} {name}", row.proto_label(), row.port()),
        None => format!("{} {}", row.proto_label(), row.port()),
    }
}

/// Stop the process again after re-checking that it is still allowed.
/// Refuses from a past moment (`present` false), where the row says nothing
/// about what runs now.
pub(super) fn stop(row: &Row, fake: bool, present: bool) -> String {
    if !present {
        return BACK_TO_LIVE.to_owned();
    }
    if fake {
        return "Demo data: no process was stopped.".to_owned();
    }
    if let Err(refusal) = stop_of(row, false) {
        return refusal.text();
    }
    match actions::stop(row.id.owner) {
        Ok(done) => format!("{} {done}", row.shown),
        Err(error) => format!("Could not stop {}: {error}", row.shown),
    }
}
