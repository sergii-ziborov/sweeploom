//! Network screen, Map tab: the Sankey over the whole machine.

use eframe::egui::Ui;

use super::ctx::NetCtx;
use super::flows_view::{self, Place};
use super::sankey_paths::Weight;
use super::sankey_view::{self, Click};
use super::toolbar::{self, Bar};
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::top_tabs::NetView;

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    let mut state = std::mem::take(&mut app.net.ui);
    let click = {
        let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None);
        let place = Place {
            table: "flows-screen",
            panel: "screen-flow-detail",
            panel_width: 360.0,
            with_process: true,
            keys: false,
            enter_opens: true,
        };
        let set = flows_view::rows(ui, &ctx, &state, &place);
        toolbar::draw(
            ui,
            &ctx,
            &mut state,
            set.summary,
            Bar {
                switcher: false,
                map: true,
            },
        );
        ui.add_space(4.0);
        let weight = if state.bytes_weight {
            Weight::Bytes
        } else {
            Weight::Connections
        };
        sankey_view::show(
            ui,
            &ctx,
            "map-screen",
            weight,
            state.map_loopback,
            state.paused,
        )
    };
    app.net.ui = state;
    match click {
        Some(Click::App(key)) => app.inspect.open_map(Subject::Process(key), None),
        Some(Click::Dest(name)) => {
            app.net.ui.filter = name;
            app.net.ui.selected = None;
            app.net.view = NetView::Flows;
        }
        None => {}
    }
}
