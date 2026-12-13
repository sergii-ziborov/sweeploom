//! Rows of the Ports tab, kept per sample, and what a selection does when the
//! shown moment changes.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::Ui;
use sweeploom_core::ProcessKey;
use sweeploom_network::Firewall;

use super::ghost::{self, Ghost};
use super::row::{self, Row, RowId};
use super::{Fake, PortsState, inputs};
use crate::app::SweepLoomApp;
use crate::netview::ctx::NetCtx;
use crate::rewind;

/// Rows with what they were built from. The sources are held, not their
/// addresses: a dropped `Arc` frees its address for the next read.
#[derive(Clone)]
struct Cached {
    epoch: u32,
    firewall: Arc<Firewall>,
    fake: Option<Arc<Fake>>,
    rows: Arc<Vec<Row>>,
}

impl Cached {
    fn is_for(&self, epoch: u32, firewall: &Arc<Firewall>, fake: &Option<Arc<Fake>>) -> bool {
        let same_fake = match (&self.fake, fake) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.epoch == epoch && Arc::ptr_eq(&self.firewall, firewall) && same_fake
    }
}

/// Stop from a past row: back to live first, then the live row decides.
pub(super) fn stop_live(app: &mut SweepLoomApp, state: &mut PortsState, id: RowId) {
    let open = ghost::open_now(app, id);
    rewind::resume(app);
    if open {
        state.stop = Some(id);
    } else {
        state.note = Some(format!("Port {} is not open now.", id.port));
    }
}

/// The rows for this sample and firewall, rebuilt only when either changes.
pub(super) fn rows(
    ui: &Ui,
    ctx: &NetCtx,
    state: &PortsState,
    firewall: &Arc<Firewall>,
    running: Option<&HashSet<ProcessKey>>,
) -> Arc<Vec<Row>> {
    let epoch = ctx.history.epoch;
    let slot = ui.id().with("ports-rows");
    if let Some(hit) = ui.data(|data| data.get_temp::<Cached>(slot))
        && hit.is_for(epoch, firewall, &state.fake)
    {
        return hit.rows;
    }
    let found = match &state.fake {
        Some(fake) => row::build(&fake.inputs, firewall),
        None => row::build(&inputs::live(ctx, running), firewall),
    };
    let fresh = Arc::new(found);
    ui.data_mut(|data| {
        data.insert_temp(
            slot,
            Cached {
                epoch,
                firewall: Arc::clone(firewall),
                fake: state.fake.clone(),
                rows: Arc::clone(&fresh),
            },
        );
    });
    fresh
}

/// Keep or drop the selection for the rows shown. While a past moment shows, a
/// selected port that was not open then stays selected, as a ghost.
pub(super) fn selection(
    ui: &Ui,
    app: &SweepLoomApp,
    ctx: &NetCtx,
    state: &mut PortsState,
    all: &[Row],
    view: &[&Row],
) -> Option<Ghost> {
    let id = state.selected?;
    if let Some(row) = view.iter().find(|row| row.id == id) {
        if ctx.rewind.is_some() {
            ghost::remember(ui.ctx(), row);
        }
        return None;
    }
    if ctx.at.is_some() && !all.iter().any(|row| row.id == id) {
        return Some(ghost::of(ui.ctx(), app, id));
    }
    state.selected = None;
    None
}
