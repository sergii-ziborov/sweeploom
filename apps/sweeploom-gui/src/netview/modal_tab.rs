//! The Inspector's Network tab: toolbar, then the Flows table with details or
//! the Sankey map, over the processes in scope.

use std::collections::HashSet;

use eframe::egui::Ui;
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::flows_table::TableEvent;
use super::flows_view::{self, Place};
use super::sankey_paths::Weight;
use super::sankey_view::{self, Click};
use super::toolbar::{self, Bar};
use super::{ModalNet, ModalView};
use crate::app::SweepLoomApp;
use crate::inspect::{Action, Scope};

/// Draw the tab for `scope`. Returns the scope change a click asked for.
pub(crate) fn modal_tab(
    app: &SweepLoomApp,
    ui: &mut Ui,
    net: &mut ModalNet,
    scope: &[ProcessKey],
) -> Option<Action> {
    let keys: HashSet<ProcessKey> = scope.iter().copied().collect();
    let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), Some(&keys));
    let place = Place {
        table: "flows-modal",
        panel: "flow-detail",
        panel_width: 340.0,
        with_process: scope.len() > 1,
        keys: true,
        enter_opens: false,
    };
    let set = flows_view::rows(ui, &ctx, net, &place);
    let map = net.view == ModalView::Map;
    toolbar::draw(
        ui,
        &ctx,
        net,
        set.summary,
        Bar {
            switcher: true,
            map,
        },
    );
    ui.add_space(4.0);
    let mut target = None;
    if map {
        let weight = if net.bytes_weight {
            Weight::Bytes
        } else {
            Weight::Connections
        };
        match sankey_view::show(ui, &ctx, "map-modal", weight, net.map_loopback, net.paused) {
            Some(Click::App(key)) => target = Some(key),
            Some(Click::Dest(name)) => {
                net.view = ModalView::Flows;
                net.filter = name;
                net.selected = None;
            }
            None => {}
        }
    } else if let Some(TableEvent::Process(key)) = flows_view::show(ui, &ctx, net, &set, &place) {
        target = Some(key);
    }
    // Narrowing only means something when the subject has several processes.
    target
        .filter(|_| scope.len() > 1)
        .map(|key| Action::Scope(Scope::One(key)))
}
