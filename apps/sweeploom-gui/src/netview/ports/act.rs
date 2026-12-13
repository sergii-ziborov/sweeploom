//! What the buttons of the Ports tab do, and the stop confirmation.

use eframe::egui::Ui;
use sweeploom_network::{StopAccess, stop_access};

use super::PortsState;
use super::actions::{self, Action, ElevatedActions, NoHelper, Target};
use super::detail::{self, Event};
use super::row::Row;
use super::screen::Act;
use super::stop_dialog::{self, Info, Outcome};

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

pub(super) fn react(ui: &Ui, row: &Row, event: Event, state: &mut PortsState) -> Option<Act> {
    match event {
        Event::Inspect => Some(Act::Inspect(row.id.owner, row.port())),
        Event::Alert(id) => Some(Act::Alert(id)),
        Event::Rule => Some(Act::Rule),
        Event::Copy => {
            ui.ctx().copy_text(detail::copy_text(row));
            state.note = Some("Copied.".to_owned());
            None
        }
        Event::Stop => {
            state.stop = Some(row.id);
            None
        }
        Event::Elevated(action) => {
            state.note = Some(elevated(action, row));
            None
        }
    }
}

/// Run an elevated action through the helper. Only reachable once a helper
/// reports itself ready; until then the buttons are disabled.
fn elevated(action: Action, row: &Row) -> String {
    let helper = NoHelper;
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

/// The stop confirmation, when one is open.
pub(super) fn dialog(ui: &Ui, state: &mut PortsState, all: &[Row]) {
    let Some(id) = state.stop else {
        return;
    };
    let Some(row) = all.iter().find(|row| row.id == id) else {
        state.stop = None;
        return;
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
        Outcome::Open => {}
        Outcome::Cancel => state.stop = None,
        Outcome::Confirm => {
            state.stop = None;
            state.note = Some(stop(row, state.fake.is_some()));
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
pub(super) fn stop(row: &Row, fake: bool) -> String {
    if fake {
        return "Demo data: no process was stopped.".to_owned();
    }
    // The row may come from a past moment. Stopping is a present-tense action
    // (the screen cannot resume from here; R3b replaces this with the guard).
    if crate::rewind::spawns_held() {
        return "Go back to live first, then confirm the stop again.".to_owned();
    }
    if let Err(refusal) = stop_of(row, false) {
        return refusal.text();
    }
    match actions::stop(row.id.owner) {
        Ok(done) => format!("{} {done}", row.shown),
        Err(error) => format!("Could not stop {}: {error}", row.shown),
    }
}
