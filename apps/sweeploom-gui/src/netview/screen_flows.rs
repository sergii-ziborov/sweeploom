//! Network screen, Flows tab: every connection of every process.

use eframe::egui::Ui;

use super::ctx::NetCtx;
use super::flows_table::TableEvent;
use super::flows_view::{self, Place};
use super::rewind_ghost;
use super::toolbar::{self, Bar, ToolbarAct};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::rewind::{self, GhostAct};

/// What the frame asks of the rest of the app, besides the table's own event.
#[derive(Default)]
struct Asked {
    table: Option<TableEvent>,
    bar: Option<ToolbarAct>,
    jump: Option<std::time::SystemTime>,
}

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    // The view state is taken out so the draw can read the rest of the app.
    let ghost = app
        .net
        .ui
        .selected
        .and_then(|key| rewind_ghost::flow(app, key));
    let mut state = std::mem::take(&mut app.net.ui);
    let mut asked = Asked::default();
    {
        let text = ghost.as_ref().map(|(_, _, text)| text.clone());
        let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None)
            .with_watch(&app.watch)
            .with_rewind(app)
            .with_ghost(text);
        // With the timeline on, its pause replaces the screen's own.
        state.paused &= ctx.rewind.is_none();
        let place = Place {
            table: "flows-screen",
            panel: "screen-flow-detail",
            panel_width: 360.0,
            with_process: true,
            keys: !app.inspect.is_open(),
            enter_opens: true,
        };
        let set = flows_view::rows(ui, &ctx, &state, &place);
        let bar = Bar {
            switcher: false,
            map: false,
        };
        asked.bar = toolbar::draw(ui, &ctx, &mut state, set.summary, bar);
        ui.add_space(4.0);
        if let Some((subject, name, _)) = &ghost
            && let Some(GhostAct::Jump(at)) = rewind::ghost_row(ui, app, subject, name)
        {
            asked.jump = Some(at);
        }
        asked.table = flows_view::show(ui, &ctx, &mut state, &set, &place);
    }
    app.net.ui = state;
    match asked.bar {
        Some(ToolbarAct::Pause) => rewind::pause(app),
        Some(ToolbarAct::Resume) => rewind::resume(app),
        None => {}
    }
    if let Some(at) = asked.jump {
        rewind::seek(app, at);
    }
    match asked.table {
        Some(TableEvent::Open(key)) => app.inspect.open_flow(key.owner, key, None),
        Some(TableEvent::Process(key)) => {
            app.inspect
                .open(Subject::Process(key), InspectTab::Network, None);
        }
        Some(TableEvent::Alert(id)) => crate::watch::open_alert(app, id),
        None => {}
    }
}
