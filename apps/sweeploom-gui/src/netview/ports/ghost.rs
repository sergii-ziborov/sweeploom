//! The Ports tab at a past moment: the selected row that was not open then (a
//! ghost), and what "now" means for the actions.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_network::Scope;
use sweeploom_rewind::{FlowId, Presence, Subject};

use super::row::{Row, RowId};
use crate::app::SweepLoomApp;
use crate::netview::ctx::NetCtx;
use crate::netview::rewind_ghost::{self, PORT};
use crate::rewind;

/// A selected port the shown moment does not hold.
pub(super) struct Ghost {
    /// What the timeline knows it by.
    pub subject: Subject,
    /// `node.exe Â· port 5173`.
    pub name: String,
    /// The whole sentence, for the detail pane.
    pub text: String,
}

/// Where the last selected row is kept while it is on screen, so a moment that
/// lacks it can still name it.
fn slot() -> egui::Id {
    egui::Id::new("ports-ghost-row")
}

/// Keep `row` as the one a ghost would name.
pub(super) fn remember(ctx: &egui::Context, row: &Row) {
    ctx.data_mut(|data| data.insert_temp(slot(), row.clone()));
}

/// Addresses the row may have been bound to.
fn binds(id: RowId, kept: Option<&Row>) -> Vec<IpAddr> {
    if let Some(row) = kept {
        return row.binds.clone();
    }
    match id.scope {
        Scope::Localhost => vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()],
        Scope::AllInterfaces => vec![Ipv4Addr::UNSPECIFIED.into(), Ipv6Addr::UNSPECIFIED.into()],
        Scope::Lan | Scope::Public => Vec::new(),
    }
}

/// The listener's identity on the timeline: the first bind it knows. A process
/// with no known bind stands in for the port.
fn subject_of(app: &SweepLoomApp, id: RowId, kept: Option<&Row>) -> Subject {
    let listeners = binds(id, kept).into_iter().map(|ip| {
        Subject::Flow(FlowId {
            owner: id.owner,
            proto: id.proto,
            local: SocketAddr::new(ip, id.port),
            remote: None,
        })
    });
    let all: Vec<Subject> = listeners.collect();
    let known = |subject: &&Subject| rewind::presence(app, subject) != Presence::Unknown;
    let found = all.iter().find(known).or(all.first());
    found.copied().unwrap_or(Subject::Process(id.owner))
}

/// The ghost of `id` at the shown moment.
pub(super) fn of(ctx: &egui::Context, app: &SweepLoomApp, id: RowId) -> Ghost {
    let kept = ctx
        .data(|data| data.get_temp::<Row>(slot()))
        .filter(|row| row.id == id);
    let name = match &kept {
        Some(row) => format!("{} \u{00b7} port {}", row.shown, id.port),
        None => format!("Port {}", id.port),
    };
    let subject = subject_of(app, id, kept.as_ref());
    let shown = rewind::shown_at(app).map(rewind::hms).unwrap_or_default();
    let text = rewind_ghost::sentence(app, &subject, &name, PORT)
        .unwrap_or_else(|| format!("{name} \u{00b7} not listening at {shown}"));
    Ghost {
        subject,
        name,
        text,
    }
}

/// The processes that run now, when `ctx` shows a past moment: the only owners
/// whose pids still mean what they meant (D13). `None` live.
pub(super) fn running(app: &SweepLoomApp, ctx: &NetCtx) -> Option<HashSet<ProcessKey>> {
    ctx.at?;
    let now = rewind::live(app).snapshot;
    Some(now.map_or_else(HashSet::new, |set| {
        set.processes.iter().map(|process| process.key).collect()
    }))
}

/// A listener with this owner, protocol, port and scope is open now.
pub(super) fn open_now(app: &SweepLoomApp, id: RowId) -> bool {
    rewind::live(app).flows.iter().any(|record| {
        record.is_listener()
            && !record.is_closed()
            && record.key.owner == id.owner
            && record.key.proto == id.proto
            && record.key.local.port() == id.port
            && sweeploom_network::scope_of(record.key.local.ip()) == id.scope
    })
}

/// Shot hook: select the first row listening on `port` at the shown moment and
/// remember it, so a later moment can show it as a ghost.
#[cfg(debug_assertions)]
pub(crate) fn select_for_shot(app: &mut SweepLoomApp, ctx: &egui::Context, port: u16) {
    let rows = {
        let net = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None).with_rewind(app);
        let keys = running(app, &net);
        super::row::build(
            &super::inputs::live(&net, keys.as_ref()),
            &sweeploom_network::Firewall::Loading,
        )
    };
    if let Some(row) = rows.iter().find(|row| row.port() == port) {
        remember(ctx, row);
        app.net.ports.selected = Some(row.id);
    }
}
