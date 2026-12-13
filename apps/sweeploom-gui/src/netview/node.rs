//! Sankey node detail modal: state, entry points, where it was opened from and
//! what its buttons do. Drawing lives in `node_modal` and `node_body`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_core::ProcessKey;

use super::ModalNet;
use super::ctx::NetCtx;
use super::flow_history::FlowKey;
use super::node_apply::apply;
use super::node_cook::cooked;
use super::node_facts::NodeFacts;
use super::node_modal;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::watch::{AlertBrief, AlertId};

static NEXT_SERIAL: AtomicU64 = AtomicU64::new(1);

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
    /// A band of the map: one app's traffic through a service, and to one
    /// destination for a Service to Destination band.
    Link {
        /// The app's image name.
        app: String,
        /// The map's representative process of the app.
        rep: Option<ProcessKey>,
        /// The app is a single process, so a pid can name it.
        single: bool,
        /// Service label.
        service: String,
        /// Destination group of a stage-2 band.
        dest: Option<String>,
    },
    /// The folded "Other (k)" node of a column.
    Other {
        /// Map column.
        col: u8,
        /// Label with its count.
        label: String,
        /// Names folded into it.
        members: Vec<String>,
        /// Members that are also a named node on the map.
        also: Vec<String>,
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

impl NodeOpen {
    /// A modal for `node`, on its Details tab.
    #[must_use]
    pub(crate) fn new(node: NodeRef, bytes: bool, loopback: bool) -> Self {
        Self {
            node,
            back: None,
            tab: NodeTab::Details,
            bytes,
            loopback,
            opened_at: Instant::now(),
            serial: NEXT_SERIAL.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// The same modal on another node (a member, or back to the Other node).
    /// Keeps the fade finished and takes fresh ids.
    pub(super) fn moved(&self, node: NodeRef, back: Option<NodeRef>) -> Self {
        Self {
            node,
            back,
            tab: NodeTab::Details,
            opened_at: self.opened_at,
            serial: NEXT_SERIAL.fetch_add(1, Ordering::Relaxed),
            ..self.clone()
        }
    }
}

/// Where the modal was opened from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// The Network screen's Map tab.
    Screen,
    /// The Inspector's Network tab.
    Inspector,
}

/// What a click in the modal asks for.
pub(super) enum NodeAction {
    Close,
    Tab(NodeTab),
    /// Flows, filtered to this text.
    Show(String),
    InspectApp(ProcessKey),
    Copy(String),
    Alert(AlertId),
    /// Open a member of an Other node.
    Member(NodeRef),
    /// Back to the Other node.
    Back,
    /// Show this connection in Flows.
    Flow(FlowKey),
}

/// Facts and alerts of the open node, computed once per sample.
pub(super) struct Cooked {
    pub facts: NodeFacts,
    pub alerts: Vec<AlertBrief>,
}

/// Draw the node modal for whichever `ModalNet` holds one, the Inspector's
/// first. Call after `inspect::show`.
pub(crate) fn show_node(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let (origin, taken) = if app.inspect.net().is_some_and(|net| net.node.is_some()) {
        (
            Origin::Inspector,
            app.inspect.net_mut().and_then(|net| net.node.take()),
        )
    } else if app.nav == Nav::Network {
        (Origin::Screen, app.net.ui.node.take())
    } else {
        // A node of the Network screen does not follow the user to other screens.
        app.net.ui.node = None;
        return;
    };
    let Some(mut open) = taken else {
        return;
    };
    let keys = (origin == Origin::Inspector).then(|| app.inspect.scope_keys(app));
    let actions = {
        let scope: Option<HashSet<ProcessKey>> = keys.as_ref().map(|k| k.iter().copied().collect());
        let net = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), scope.as_ref())
            .with_watch(&app.watch)
            .with_rewind(app);
        let paused = match origin {
            Origin::Screen => app.net.ui.paused,
            Origin::Inspector => app.inspect.net().is_some_and(|net| net.paused),
        };
        let cooked = cooked(ctx, &net, &open, paused);
        let view = node_modal::View {
            open: &open,
            net: &net,
            cooked: &cooked,
            cadence: app.prefs.power.sample_interval(),
            over_inspector: origin == Origin::Inspector,
        };
        node_modal::draw(ctx, &view)
    };
    let keep = apply(ctx, app, origin, &mut open, actions);
    if !keep {
        return;
    }
    match origin {
        Origin::Screen => app.net.ui.node = Some(open),
        Origin::Inspector => {
            if let Some(net) = app.inspect.net_mut() {
                net.node = Some(open);
            }
        }
    }
}

/// True when either `ModalNet` holds a node (keyboard gating).
pub(crate) fn node_open(app: &SweepLoomApp) -> bool {
    app.net.ui.node.is_some() || app.inspect.net().is_some_and(|net| net.node.is_some())
}

/// How long the Copy button says "Copied".
pub(super) const COPIED_FOR: Duration = Duration::from_millis(1500);

impl ModalNet {
    /// Open the modal for a map click. The map's weight and loopback setting
    /// travel with it, so the facts count what the map counted.
    pub(crate) fn open_node(&mut self, node: NodeRef, bytes: bool) {
        self.node = Some(NodeOpen::new(node, bytes, self.map_loopback));
    }
}
