//! The Ports tab: summary, filter, table and details, laid out for the space.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Margin, ScrollArea, Ui};
use sweeploom_core::ProcessKey;
use sweeploom_network::Firewall;

use super::actions::{ElevatedActions, NoHelper};
use super::detail::{self, Facts};
use super::row::{self, Filter, Row, RowId, counts};
use super::{Fake, PortsState, act, inputs, table};
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::netview::ctx::NetCtx;
use crate::watch::AlertId;
use crate::widgets::{self, fit};

/// Body width from which the details dock to the right.
const DOCK_WIDTH: f32 = 1180.0;

/// What the frame asks of the rest of the app.
pub(super) enum Act {
    Inspect(ProcessKey, u16),
    Alert(AlertId),
    Rule,
}

/// Rows with what they were built from. The sources are held, not their
/// addresses: a dropped `Arc` frees its address for the next read.
#[derive(Clone)]
struct Cached {
    epoch: u32,
    firewall: Arc<Firewall>,
    fake: Option<Arc<Fake>>,
    rows: Arc<Vec<Row>>,
}

impl Cached {
    fn is_for(&self, epoch: u32, firewall: &Arc<Firewall>, fake: &Option<Arc<Fake>>) -> bool {
        let same_fake = match (&self.fake, fake) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.epoch == epoch && Arc::ptr_eq(&self.firewall, firewall) && same_fake
    }
}

/// Draw the tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut Ui) {
    let mut state = std::mem::take(&mut app.net.ports);
    let act = draw(app, ui, &mut state);
    app.net.ports = state;
    match act {
        Some(Act::Inspect(owner, port)) => {
            app.inspect
                .open_filtered(Subject::Process(owner), format!("port:{port}"), None);
        }
        Some(Act::Alert(id)) => crate::watch::open_alert(app, id),
        Some(Act::Rule) => crate::watch::open_rule(app, detail::RULE),
        None => {}
    }
}

/// The rows for this sample and firewall, rebuilt only when either changes.
fn rows(ui: &Ui, ctx: &NetCtx, state: &PortsState, firewall: &Arc<Firewall>) -> Arc<Vec<Row>> {
    let epoch = ctx.history.epoch;
    let slot = ui.id().with("ports-rows");
    if let Some(hit) = ui.data(|data| data.get_temp::<Cached>(slot))
        && hit.is_for(epoch, firewall, &state.fake)
    {
        return hit.rows;
    }
    let found = match &state.fake {
        Some(fake) => row::build(&fake.inputs, firewall),
        None => row::build(&inputs::live(ctx), firewall),
    };
    let fresh = Arc::new(found);
    ui.data_mut(|data| {
        data.insert_temp(
            slot,
            Cached {
                epoch,
                firewall: Arc::clone(firewall),
                fake: state.fake.clone(),
                rows: Arc::clone(&fresh),
            },
        );
    });
    fresh
}

fn draw(app: &SweepLoomApp, ui: &mut Ui, state: &mut PortsState) -> Option<Act> {
    let ctx = NetCtx::new(&app.net.flows, app.snapshot.as_ref(), None).with_watch(&app.watch);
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
    let all = rows(ui, &ctx, state, &firewall);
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
    if state
        .selected
        .is_some_and(|id| !view.iter().any(|row| row.id == id))
    {
        state.selected = None;
    }
    let act = fit::trailing(ui, 0.0, |ui, _| {
        if ui.available_width() >= DOCK_WIDTH {
            docked(ui, app, &ctx, &view, state)
        } else {
            stacked(ui, app, &ctx, &view, state)
        }
    });
    act::dialog(ui, state, &all);
    act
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

fn docked(
    ui: &mut Ui,
    app: &SweepLoomApp,
    ctx: &NetCtx,
    view: &[&Row],
    state: &mut PortsState,
) -> Option<Act> {
    let mut act = None;
    let frame = egui::Frame::NONE.inner_margin(Margin {
        left: 12,
        right: 0,
        top: 0,
        bottom: 0,
    });
    let selected = state.selected;
    egui::SidePanel::right("ports-detail")
        .resizable(true)
        .default_width(380.0)
        .width_range(300.0..=480.0)
        .frame(frame)
        .show_inside(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("ports-detail-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    act = pane(ui, app, view, selected, state);
                });
        });
    let height = ui.available_height();
    let open = list(ui, app, ctx, view, state, height);
    open.or(act)
}

fn stacked(
    ui: &mut Ui,
    app: &SweepLoomApp,
    ctx: &NetCtx,
    view: &[&Row],
    state: &mut PortsState,
) -> Option<Act> {
    let total = ui.available_height();
    let table_h = (total * 0.5).max(120.0).min(total);
    let mut act = list(ui, app, ctx, view, state, table_h);
    ui.add_space(8.0);
    let selected = state.selected;
    let height = ui.available_height().max(60.0);
    ScrollArea::vertical()
        .id_salt("ports-detail-scroll-below")
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            act = pane(ui, app, view, selected, state).or(act.take());
        });
    act
}

fn list(
    ui: &mut Ui,
    app: &SweepLoomApp,
    ctx: &NetCtx,
    view: &[&Row],
    state: &mut PortsState,
    height: f32,
) -> Option<Act> {
    let keys = !app.inspect.is_open() && state.stop.is_none();
    let open = table::draw(
        ui,
        ctx,
        view,
        &mut state.selected,
        &mut state.sort,
        height,
        keys,
    );
    open.and_then(|id| view.iter().find(|row| row.id == id))
        .map(|row| Act::Inspect(row.id.owner, row.port()))
}

/// The details of the selected row, or the hint.
fn pane(
    ui: &mut Ui,
    app: &SweepLoomApp,
    view: &[&Row],
    selected: Option<RowId>,
    state: &mut PortsState,
) -> Option<Act> {
    let Some(row) = selected.and_then(|id| view.iter().find(|row| row.id == id)) else {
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
    let fake = state.fake.is_some();
    let facts = Facts {
        row,
        now: SystemTime::now(),
        watch: watch_of(app, row),
        stop: act::stop_of(row, fake),
        helper: NoHelper.ready(),
        note: state.note.as_deref(),
    };
    let event = detail::draw(ui, &facts)?;
    act::react(ui, row, event, state)
}

fn watch_of(app: &SweepLoomApp, row: &Row) -> Option<detail::WatchState> {
    if crate::edition::STORE {
        return None;
    }
    let alert = app
        .watch
        .listen_alert(row.id.owner, row.proto(), row.port());
    Some(detail::watch_state(
        row,
        alert,
        app.watch.rule_on(detail::RULE),
    ))
}
