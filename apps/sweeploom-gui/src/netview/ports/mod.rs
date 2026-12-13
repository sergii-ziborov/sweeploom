//! Network screen, Ports tab: every open TCP and UDP port, who owns it, how
//! far it can be reached and what can be done about it. The verdicts come
//! from `sweeploom_network::ports` (bind scope, firewall rules read without
//! administrator rights, exposure reasoning); this module draws them.

use std::sync::Arc;

use sweeploom_network::Firewall;

mod act;
mod actions;
mod detail;
mod detail_facts;
#[cfg(any(test, debug_assertions))]
pub(crate) mod fixtures;
mod ghost;
mod inputs;
mod row;
mod screen;
mod screen_rows;
mod stop_dialog;
mod table;
mod table_keys;

#[cfg(debug_assertions)]
pub(crate) use ghost::select_for_shot;
pub(crate) use row::Filter;
pub(crate) use row::Input;
use row::{RowId, SortKey};
pub(crate) use screen::ui;

/// Synthetic listeners and firewall for the shot tour and the tests.
#[derive(Debug)]
pub(crate) struct Fake {
    /// The listening sockets.
    pub inputs: Vec<Input>,
    /// The firewall that judges them.
    pub firewall: Arc<Firewall>,
}

/// What the Ports tab remembers between frames.
#[derive(Debug, Default)]
pub(crate) struct PortsState {
    /// The selected row.
    pub(crate) selected: Option<RowId>,
    /// Table order.
    pub(crate) sort: SortKey,
    /// Which rows the table lists.
    pub(crate) filter: Filter,
    /// The row whose process the user is asked to stop.
    stop: Option<RowId>,
    /// What the last action did.
    note: Option<String>,
    /// Demo data replaces the live listeners; no action touches a process.
    fake: Option<Arc<Fake>>,
}

impl PortsState {
    /// Test and shot hook: show `fake` instead of the live sockets.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn inject_fake(&mut self, fake: Fake) {
        self.fake = Some(Arc::new(fake));
        self.selected = None;
    }

    /// Shot hook: select the first row listening on `port`.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn select_port(&mut self, port: u16) {
        let Some(fake) = &self.fake else {
            return;
        };
        let rows = row::build(&fake.inputs, &fake.firewall);
        self.selected = rows.iter().find(|row| row.port() == port).map(|row| row.id);
    }

    /// Shot hook: ask to stop the process behind the selected row.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn ask_stop(&mut self) {
        self.stop = self.selected;
    }

    /// Switch the table to the rows `filter` keeps.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }
}

#[cfg(test)]
mod rewind_tests;
#[cfg(test)]
mod screen_tests;
