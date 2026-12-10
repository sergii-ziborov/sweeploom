//! Network screen, Flows tab: every connection of every process.

use eframe::egui::Ui;

use super::ctx::NetCtx;
use super::flows_table::TableEvent;
use super::flows_view::{self, Place};
use super::toolbar::{self, Bar};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    // The view state is taken out so the draw can read the rest of the app.
    let mut state = std::mem::take(&mut app.net.ui);
    let event = {
        let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None).with_watch(&app.watch);
        let place = Place {
            table: "flows-screen",
            panel: "screen-flow-detail",
            panel_width: 360.0,
            with_process: true,
            keys: !app.inspect.is_open(),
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
                map: false,
            },
        );
        ui.add_space(4.0);
        flows_view::show(ui, &ctx, &mut state, &set, &place)
    };
    app.net.ui = state;
    match event {
        Some(TableEvent::Open(key)) => app.inspect.open_flow(key.owner, key, None),
        Some(TableEvent::Process(key)) => {
            app.inspect
                .open(Subject::Process(key), InspectTab::Network, None);
        }
        Some(TableEvent::Alert(id)) => crate::watch::open_alert(app, id),
        None => {}
    }
}
