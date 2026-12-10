//! What the node modal's buttons do to the rest of the app.

use eframe::egui;
use sweeploom_core::ProcessKey;

use super::ModalView;
use super::flow_history::FlowKey;
use super::node::{NodeAction, NodeOpen, Origin};
use super::node_modal;
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::top_tabs::NetView;
/// Fold the actions in. Returns false when the modal is done.
pub(super) fn apply(
    ctx: &egui::Context,
    app: &mut SweepLoomApp,
    origin: Origin,
    open: &mut NodeOpen,
    actions: Vec<NodeAction>,
) -> bool {
    let mut keep = true;
    for action in actions {
        match action {
            NodeAction::Close => keep = false,
            NodeAction::Tab(tab) => open.tab = tab,
            NodeAction::Copy(text) => {
                ctx.copy_text(text);
                node_modal::mark_copied(ctx, open.serial);
            }
            NodeAction::Member(node) => *open = open.moved(node, Some(open.node.clone())),
            NodeAction::Back => {
                if let Some(back) = open.back.clone() {
                    *open = open.moved(back, None);
                }
            }
            NodeAction::Show(text) => {
                show_connections(app, origin, text);
                keep = false;
            }
            NodeAction::InspectApp(key) => {
                inspect_app(app, origin, key);
                keep = false;
            }
            NodeAction::Flow(key) => {
                open_flow(app, origin, key);
                keep = false;
            }
            NodeAction::Alert(id) => {
                crate::watch::open_alert(app, id);
                keep = false;
            }
        }
    }
    keep
}

/// Flows tab, filtered; nothing selected.
fn show_connections(app: &mut SweepLoomApp, origin: Origin, text: String) {
    match origin {
        Origin::Screen => {
            app.net.view = NetView::Flows;
            app.net.ui.filter = text;
            app.net.ui.selected = None;
        }
        Origin::Inspector => {
            if let Some(net) = app.inspect.net_mut() {
                net.view = ModalView::Flows;
                net.filter = text;
                net.selected = None;
            }
        }
    }
}

/// The app's Inspector: narrow the open one when the process is in scope.
fn inspect_app(app: &mut SweepLoomApp, origin: Origin, rep: ProcessKey) {
    if origin == Origin::Inspector {
        let keys = app.inspect.scope_keys(app);
        if keys.len() > 1 && keys.contains(&rep) {
            app.inspect.focus(rep);
            return;
        }
    }
    app.inspect
        .open(Subject::Process(rep), InspectTab::Overview, None);
}

/// A connection, selected in Flows.
fn open_flow(app: &mut SweepLoomApp, origin: Origin, key: FlowKey) {
    match origin {
        Origin::Screen => app.inspect.open_flow(key.owner, key, None),
        Origin::Inspector => {
            if let Some(net) = app.inspect.net_mut() {
                net.view = ModalView::Flows;
                net.selected = Some(key);
            }
        }
    }
}
