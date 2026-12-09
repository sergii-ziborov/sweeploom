//! Network UI state shared by the Network screen and the Inspector modal.
//!
//! Contract module: views are filled in by the Network package.
#![allow(dead_code)]

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::top_tabs::NetView;

mod flow_history;

pub(crate) use flow_history::{FlowHistory, FlowKey};

/// Sub-view inside the modal's Network tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ModalView {
    /// Connection table.
    #[default]
    Flows,
    /// Sankey map.
    Map,
}

/// Network tab state kept while the modal is open.
#[derive(Clone, Debug)]
pub(crate) struct ModalNet {
    /// Flows or Map.
    pub view: ModalView,
    /// Selected connection.
    pub selected: Option<FlowKey>,
    /// Filter text such as `port:5173`.
    pub filter: String,
    /// Include loopback traffic.
    pub loopback: bool,
    /// Freeze the table.
    pub paused: bool,
}

impl Default for ModalNet {
    fn default() -> Self {
        Self {
            view: ModalView::default(),
            selected: None,
            filter: String::new(),
            loopback: true,
            paused: false,
        }
    }
}

/// Network screen state.
#[derive(Default)]
pub(crate) struct NetScreen {
    /// Selected sub-view.
    pub view: NetView,
    /// Flow history fed by every sample.
    pub flows: FlowHistory,
}

impl NetScreen {
    /// Fold one live sample in. O(flows); runs on the UI thread.
    pub(crate) fn ingest(&mut self, snapshot: &ProcessSnapshotSet) {
        self.flows.ingest(snapshot);
    }

    /// Test and shot hook: seed deterministic flows.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self) {}
}

/// The modal's Network tab. Placeholder until the Network package lands.
pub(crate) fn modal_tab(
    _app: &SweepLoomApp,
    ui: &mut egui::Ui,
    _net: &mut ModalNet,
    _scope: &[ProcessKey],
) {
    ui.label("Network details are not available yet.");
}
