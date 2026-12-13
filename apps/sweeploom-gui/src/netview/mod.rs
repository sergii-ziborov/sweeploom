//! Network UI shared by the Network screen and the Inspector modal: flow
//! history, the flows table with its details, and the Sankey map.

mod ctx;
mod domain;
mod flow_detail;
mod flow_filter;
mod flow_history;
mod flow_last;
mod flow_record;
mod flow_rows;
mod flow_timeline;
mod flow_tint;
mod flows_cells;
mod flows_cols;
mod flows_table;
mod flows_view;
mod fmt;
mod modal_tab;
mod node;
mod node_apply;
mod node_body;
mod node_conn;
mod node_cook;
mod node_facts;
mod node_footer;
mod node_header;
mod node_link;
mod node_lists;
mod node_match;
mod node_modal;
mod node_rows;
mod node_showcase;
mod node_text;
mod ports;
mod rewind_ghost;
mod sankey_assemble;
mod sankey_click;
mod sankey_draw;
mod sankey_layout;
mod sankey_marks;
mod sankey_model;
mod sankey_paint;
mod sankey_paths;
mod sankey_tip;
mod sankey_view;
mod screen_flows;
mod screen_map;
mod service_names;
mod toolbar;
mod watch_at;

#[cfg(test)]
mod contract_tests;
#[cfg(any(test, debug_assertions))]
mod fixtures;
#[cfg(test)]
mod flow_listener_tests;
#[cfg(test)]
mod flow_rows_tests;
#[cfg(test)]
mod flow_tint_tests;
#[cfg(test)]
mod flows_probe;
#[cfg(test)]
mod flows_ui_tests;
#[cfg(test)]
mod map_click_tests;
#[cfg(test)]
mod node_action_tests;
#[cfg(test)]
mod node_facts_tests;
#[cfg(test)]
mod node_fit_tests;
#[cfg(test)]
mod node_link_tests;
#[cfg(test)]
mod node_render_tests;
#[cfg(test)]
mod node_tests;
#[cfg(test)]
mod rewind_net_tests;
#[cfg(test)]
mod sankey_hover_tests;
#[cfg(test)]
mod sankey_tests;

use sweeploom_process::ProcessSnapshotSet;

use crate::top_tabs::NetView;

pub(crate) use flow_history::FlowReplay;
pub(crate) use flow_history::{FlowHistory, FlowKey};
#[cfg(debug_assertions)]
pub(crate) use flow_rows::FlowCol;
pub(crate) use flow_rows::FlowSort;
pub(crate) use modal_tab::modal_tab;
// The Watch contract (spec W.6): these names and signatures are frozen.
#[cfg(debug_assertions)]
pub(crate) use node_showcase::Showcase;
// The Watch contract (W.6) names `NodeRef`; nothing outside netview needs it yet.
#[allow(unused_imports)]
pub(crate) use node::{NodeOpen, NodeRef, NodeTab, node_open, show_node};
#[cfg(debug_assertions)]
pub(crate) use ports::select_for_shot as ports_select_for_shot;
pub(crate) use ports::ui as ui_ports;
#[cfg(debug_assertions)]
pub(crate) use ports::{Filter as PortsFilter, fixtures::fake as fake_ports};
pub(crate) use screen_flows::ui as ui_flows;
pub(crate) use screen_map::ui as ui_map;
#[allow(unused_imports)]
pub(crate) use {
    domain::{group as dest_group, is_loopback, name_source, service, service_port},
    flow_record::FlowRecord,
    flow_rows::is_loopback_flow,
};

/// Sub-view inside the modal's Network tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ModalView {
    /// Connection table.
    #[default]
    Flows,
    /// Sankey map.
    Map,
}

/// Flows and map state: the modal's Network tab and the Network screen each own one.
#[derive(Clone, Debug)]
pub(crate) struct ModalNet {
    /// Flows or Map (the modal; the screen uses header tabs).
    pub view: ModalView,
    /// Selected connection.
    pub selected: Option<FlowKey>,
    /// Filter text such as `port:5173`.
    pub filter: String,
    /// Include loopback in the table.
    pub loopback: bool,
    /// Freeze rows, map and details.
    pub paused: bool,
    /// Show closed flows in the table.
    pub closed: bool,
    /// Show listening and bound sockets (no remote peer) in the table.
    pub listeners: bool,
    /// Table order.
    pub sort: FlowSort,
    /// Weight the map by bytes when the OS counts them.
    pub bytes_weight: bool,
    /// Include loopback in the map.
    pub map_loopback: bool,
    /// `FlowHistory::next_no` when the view was paused.
    pub pause_next_no: u32,
    /// The open Sankey node modal.
    pub node: Option<NodeOpen>,
}

impl Default for ModalNet {
    fn default() -> Self {
        Self {
            view: ModalView::default(),
            selected: None,
            filter: String::new(),
            loopback: true,
            paused: false,
            closed: false,
            listeners: false,
            sort: FlowSort::default(),
            bytes_weight: true,
            map_loopback: true,
            pause_next_no: 0,
            node: None,
        }
    }
}

/// Network screen state.
pub(crate) struct NetScreen {
    /// Selected sub-view.
    pub view: NetView,
    /// Flow history fed by every sample.
    pub flows: FlowHistory,
    /// Table and map settings of the Flows and Map tabs.
    pub ui: ModalNet,
    /// The Ports tab.
    pub ports: ports::PortsState,
    /// Seeded by the shot tour: live samples no longer replace the history.
    fake: bool,
}

impl Default for NetScreen {
    fn default() -> Self {
        Self {
            view: NetView::default(),
            flows: FlowHistory::default(),
            ui: ModalNet {
                map_loopback: false,
                ..ModalNet::default()
            },
            ports: ports::PortsState::default(),
            fake: false,
        }
    }
}

impl NetScreen {
    /// Fold one live sample in. O(flows); runs on the UI thread.
    pub(crate) fn ingest(&mut self, snapshot: &ProcessSnapshotSet) {
        if !self.fake {
            self.flows.ingest(snapshot);
        }
    }

    /// Open flows and listening sockets, for the header badges.
    pub(crate) fn counts(&self) -> (usize, usize) {
        self.flows.counts()
    }

    /// Test and shot hook: replace live ingest with a deterministic history of
    /// `owners`, with or without bytes.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(
        &mut self,
        owners: &[(sweeploom_core::ProcessKey, String)],
        bytes: bool,
    ) {
        self.flows = fixtures::history(owners, bytes);
        self.fake = true;
    }

    /// The flow with the most traffic or, without bytes, the lowest number
    /// among established ones, for shots.
    #[cfg(debug_assertions)]
    pub(crate) fn showcase_flow(&self) -> Option<FlowKey> {
        fixtures::showcase(&self.flows)
    }
}
