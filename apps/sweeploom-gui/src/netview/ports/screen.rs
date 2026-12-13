//! The Ports tab: summary, filter, table and details, laid out for the space.
//!
//! The page never scrolls. Wide, the details dock to the right of the table.
//! Narrow, they sit in a band above the table, which is the last block and
//! takes what is left.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Align, Layout, Margin, Ui, vec2};
use sweeploom_core::ProcessKey;
use sweeploom_network::Firewall;

use super::actions::{ElevatedActions, NoHelper};
use super::detail::{self, Facts};
use super::detail_facts::Shape;
use super::ghost::{self, Ghost};
use super::row::{self, Filter, Row, RowId, counts};
use super::screen_rows::{rows, selection, stop_live};
use super::{PortsState, act, table};
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::netview::ctx::NetCtx;
use crate::netview::rewind_ghost;
use crate::rewind::{self, GhostAct};
use crate::theme;
use crate::watch::AlertId;
use crate::widgets::{self, fit};

/// Body width from which the details dock to the right.
const DOCK_WIDTH: f32 = 900.0;
/// Panel height from which the details wrap their lines instead of cutting them.
const ROOMY_H: f32 = 600.0;
/// Height of the details band above the table, when it fits.
const BAND_H: f32 = 250.0;

/// What the frame asks of the rest of the app.
pub(super) enum Act {
    Inspect(ProcessKey, u16),
    Alert(AlertId),
    Rule,
    /// Back to live.
    Resume,
    /// Back to live, then ask to stop the process of this row if it is open now.
    StopLive(RowId),
    /// Go to this time.
    Jump(SystemTime),
}

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    let mut state = std::mem::take(&mut app.net.ports);
    let act = draw(app, ui, &mut state);
    match act {
        Some(Act::Inspect(owner, port)) => {
            app.inspect
                .open_filtered(Subject::Process(owner), format!("port:{port}"), None);
        }
        Some(Act::Alert(id)) => crate::watch::open_alert(app, id),
        Some(Act::Rule) => crate::watch::open_rule(app, detail::RULE),
        Some(Act::Resume) => rewind::resume(app),
        Some(Act::StopLive(id)) => stop_live(app, &mut state, id),
        Some(Act::Jump(at)) => rewind::seek(app, at),
        None => {}
    }
    app.net.ports = state;
}

fn draw(app: &SweepLoomApp, ui: &mut Ui, state: &mut PortsState) -> Option<Act> {
    let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None)
        .with_watch(&app.watch)
        .with_rewind(app);
    if state.fake.is_none() && ctx.history.now().is_none() {
        widgets::caption(ui, "Waiting for the first network sample\u{2026}");
        return None;
    }
    let firewall = match &state.fake {
        Some(fake) => Arc::clone(&fake.firewall),
        None => sweeploom_network::firewall(),
    };
    if firewall.is_loading() {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    let running = ghost::running(app, &ctx);
    let all = rows(ui, &ctx, state, &firewall, running.as_ref());
    header(ui, state, &all, &firewall);
    let mut view: Vec<&Row> = all.iter().filter(|row| state.filter.keeps(row)).collect();
    let key = state.sort;
    view.sort_by(|a, b| row::order(a, b, key));
    if view.is_empty() {
        ui.add_space(8.0);
        let text = if all.is_empty() {
            "No listening ports in the latest sample."
        } else {
            "No port matches this filter."
        };
        widgets::caption(ui, text);
        return None;
    }
    let gone = selection(ui, app, &ctx, state, &all, &view);
    let mut act = None;
    if let Some(missing) = &gone
        && let Some(GhostAct::Jump(at)) =
            rewind::ghost_row(ui, app, &missing.subject, &missing.name)
    {
        act = Some(Act::Jump(at));
    }
    let wide = ui.available_width() >= DOCK_WIDTH;
    let ask = Ask {
        app,
        ctx: &ctx,
        view: &view,
        ghost: gone.as_ref(),
    };
    if !wide {
        act = band(ui, &ask, state).or(act);
        ui.add_space(8.0);
    }
    let found = fit::trailing(ui, 0.0, |ui, _| {
        if wide {
            docked(ui, &ask, state)
        } else {
            let height = ui.available_height();
            list(ui, &ask, state, height)
        }
    });
    let dialog = act::dialog(ui, state, &all, ctx.at.is_none());
    found.or(dialog).or(act)
}

/// What the panes of one frame draw from.
struct Ask<'a> {
    app: &'a SweepLoomApp,
    ctx: &'a NetCtx<'a>,
    view: &'a [&'a Row],
    ghost: Option<&'a Ghost>,
}

/// Filter, counts and where the firewall verdicts come from.
fn header(ui: &mut Ui, state: &mut PortsState, all: &[Row], firewall: &Firewall) {
    let (total, reachable, internet) = counts(all);
    ui.horizontal_wrapped(|ui| {
        let options = [
            (Filter::All, "All"),
            (Filter::Reachable, "Reachable"),
            (Filter::Internet, "Internet"),
        ];
        widgets::segmented(ui, &mut state.filter, &options);
        widgets::caption(
            ui,
            format!(
                "{total} open \u{00b7} {reachable} reachable from other computers \u{00b7} {internet} possibly from the Internet"
            ),
        );
    });
    widgets::caption(ui, firewall.source());
    ui.add_space(4.0);
}

/// The details beside the table, in a panel that is as tall as the table.
fn docked(ui: &mut Ui, ask: &Ask, state: &mut PortsState) -> Option<Act> {
    let mut act = None;
    let frame = egui::Frame::NONE.inner_margin(Margin {
        left: 12,
        right: 0,
        top: 0,
        bottom: 0,
    });
    egui::SidePanel::right("ports-detail")
        .resizable(true)
        .default_width(380.0)
        .width_range(300.0..=480.0)
        .frame(frame)
        .show_inside(ui, |ui| {
            let shape = if ui.available_height() >= ROOMY_H {
                Shape::Roomy
            } else {
                Shape::Tight
            };
            act = pane(ui, ask, state, shape);
        });
    let height = ui.available_height();
    list(ui, ask, state, height).or(act)
}

/// The details above the table: a fixed band, so the table keeps its place
/// whether or not a port is selected.
fn band(ui: &mut Ui, ask: &Ask, state: &mut PortsState) -> Option<Act> {
    let room = ui.available_height() - (fit::TABLE_MIN + fit::TABLE_HEAD + 8.0);
    let height = BAND_H.min(room.max(120.0));
    let size = vec2(ui.available_width(), height);
    let mut act = None;
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        let frame = egui::Frame::NONE
            .fill(theme::inset(ui))
            .corner_radius(theme::RADIUS)
            .inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(height - 16.0);
            ui.set_max_height(height - 16.0);
            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
            act = pane(ui, ask, state, Shape::Strip);
        });
    });
    act
}

fn list(ui: &mut Ui, ask: &Ask, state: &mut PortsState, height: f32) -> Option<Act> {
    let keys = !ask.app.inspect.is_open() && state.stop.is_none();
    let open = table::draw(
        ui,
        ask.ctx,
        ask.view,
        &mut state.selected,
        &mut state.sort,
        height,
        keys,
    );
    open.and_then(|id| ask.view.iter().find(|row| row.id == id))
        .map(|row| Act::Inspect(row.id.owner, row.port()))
}

/// The details of the selected row, or the hint.
fn pane(ui: &mut Ui, ask: &Ask, state: &mut PortsState, shape: Shape) -> Option<Act> {
    if let Some(ghost) = ask.ghost {
        rewind_ghost::banner(ui, &ghost.text);
        return None;
    }
    let selected = state.selected;
    let Some(row) = selected.and_then(|id| ask.view.iter().find(|row| row.id == id)) else {
        widgets::caption(
            ui,
            "Click a port to see why it is open, who owns it and what you can do.",
        );
        widgets::caption(
            ui,
            "Double-click it, or press Enter, to open its process in the Inspector.",
        );
        return None;
    };
    let facts = Facts {
        row,
        now: ask.ctx.view_now(),
        watch: watch_of(ask.ctx, row),
        stop: act::stop_of(row, state.fake.is_some()),
        helper: NoHelper.ready(),
        note: state.note.as_deref(),
        rewound: ask.ctx.at.is_some(),
    };
    let event = detail::draw(ui, &facts, shape)?;
    act::react(ui, row, event, state, ask.ctx)
}

fn watch_of(ctx: &NetCtx, row: &Row) -> Option<detail::WatchState> {
    // Without Watch (the App Store edition) there is nothing to link to.
    let watch = ctx.watch?;
    let alert = ctx
        .alerts()?
        .listen_alert(row.id.owner, row.proto(), row.port());
    Some(detail::watch_state(row, alert, watch.rule_on(detail::RULE)))
}
