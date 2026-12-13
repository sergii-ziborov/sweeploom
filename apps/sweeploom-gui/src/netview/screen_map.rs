//! Network screen, Map tab: the Sankey over the whole machine.

use eframe::egui::{Ui, vec2};

use super::ctx::NetCtx;
use super::flows_view::{self, Place};
use super::sankey_paths::Weight;
use super::sankey_view::{self, Click};
use super::toolbar::{self, Bar, ToolbarAct};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::rewind;
use crate::top_tabs::NetView;
use crate::widgets::fit;

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    let mut state = std::mem::take(&mut app.net.ui);
    let (click, bytes, pause) = {
        let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None)
            .with_watch(&app.watch)
            .with_rewind(app);
        // With the timeline on, its pause replaces the screen's own.
        state.paused &= ctx.rewind.is_none();
        let place = Place {
            table: "flows-screen",
            panel: "screen-flow-detail",
            panel_width: 360.0,
            with_process: true,
            keys: false,
            enter_opens: true,
        };
        let set = flows_view::rows(ui, &ctx, &state, &place);
        let bar = Bar {
            switcher: false,
            map: true,
        };
        let pause = toolbar::draw(ui, &ctx, &mut state, set.summary, bar);
        ui.add_space(4.0);
        let weight = if state.bytes_weight {
            Weight::Bytes
        } else {
            Weight::Connections
        };
        // The map is the last block of the page: it takes what is left.
        let height = fit::rest(ui, 0.0);
        let click = ui
            .allocate_ui(vec2(ui.available_width(), height), |ui| {
                sankey_view::show(
                    ui,
                    &ctx,
                    "map-screen",
                    weight,
                    state.map_loopback,
                    state.paused,
                )
            })
            .inner;
        (
            click,
            state.bytes_weight && ctx.history.bytes_available(),
            pause,
        )
    };
    app.net.ui = state;
    match pause {
        Some(ToolbarAct::Pause) => rewind::pause(app),
        Some(ToolbarAct::Resume) => rewind::resume(app),
        None => {}
    }
    match click {
        Some(Click::Node(node)) => app.net.ui.open_node(node, bytes),
        Some(Click::InspectApp(key)) => {
            app.inspect
                .open(Subject::Process(key), InspectTab::Overview, None);
        }
        Some(band) => {
            app.net.ui.filter = band.filter().unwrap_or_default();
            app.net.ui.selected = None;
            app.net.view = NetView::Flows;
        }
        None => {}
    }
}
