//! Sankey node detail modal. P0 contract stub: the types and two no-op entry
//! points, so the screen map, the Inspector and chrome can call them already.
// Stub phase: nothing opens a node yet.
#![allow(dead_code)]

use std::time::Instant;

use eframe::egui;
use sweeploom_core::ProcessKey;

use crate::app::SweepLoomApp;

/// What the modal is about.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NodeRef {
    /// Apps are grouped by name in the map; `rep` is the map's representative process.
    App {
        /// Image name.
        name: String,
        /// Representative process.
        rep: ProcessKey,
    },
    /// A service such as "HTTPS" or "tcp/8443".
    Service {
        /// Label.
        label: String,
    },
    /// A destination group, from `domain::group`.
    Dest {
        /// Group.
        group: String,
    },
    /// The folded "Other (k)" node of a column.
    Other {
        /// Map column.
        col: u8,
        /// Label with its count.
        label: String,
        /// Names folded into it.
        members: Vec<String>,
    },
}

/// Modal tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum NodeTab {
    /// Facts.
    #[default]
    Details,
    /// Connections of the node.
    Connections,
    /// Watch alerts about the node.
    Alerts,
}

/// One open node modal.
#[derive(Clone, Debug)]
pub(crate) struct NodeOpen {
    /// The node.
    pub node: NodeRef,
    /// Set when opened from an Other member list.
    pub back: Option<NodeRef>,
    /// Selected tab.
    pub tab: NodeTab,
    /// The map's weight.
    pub bytes: bool,
    /// Loopback connections count.
    pub loopback: bool,
    /// When it opened, for the fade.
    pub opened_at: Instant,
    /// Fresh ids per open.
    pub serial: u64,
}

/// Draw the node modal for whichever `ModalNet` holds one, the Inspector's
/// first. Call after `inspect::show`. Stub: draws nothing.
pub(crate) fn show_node(_ctx: &egui::Context, _app: &mut SweepLoomApp) {}

/// True when either `ModalNet` holds a node (keyboard gating).
pub(crate) fn node_open(app: &SweepLoomApp) -> bool {
    app.net.ui.node.is_some() || app.inspect.net().is_some_and(|net| net.node.is_some())
}
