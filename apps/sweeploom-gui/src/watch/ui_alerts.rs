//! The Alerts tab: toolbar, coverage line, list and detail (spec W.8).

use std::time::SystemTime;

use eframe::egui::{self, Key, Modifiers, RichText, vec2};

use super::types::{Alert, AlertId};
use super::ui_detail::{self, Env};
use super::ui_list::{self, Item};
use super::ui_report::coverage;
use super::ui_state::{Act, UiState};
use super::ui_toolbar::{self, Counts};
use super::{ui_act, ui_groups};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::{self, fit};

/// Width of the detail pane beside the list.
const DETAIL_W: f32 = 380.0;
/// Page width from which the detail sits beside the list.
const SPLIT_W: f32 = 900.0;

fn matches(alert: &Alert, state: &UiState) -> bool {
    if alert.state.is_dismissed() && !state.dismissed {
        return false;
    }
    if !state.sev.allows(alert) || state.family.is_some_and(|f| alert.rule.family != f) {
        return false;
    }
    let needle = state.search.trim().to_lowercase();
    needle.is_empty()
        || [
            alert.title.as_str(),
            alert.actor.name.as_str(),
            alert.rule.id,
            alert.target.as_str(),
        ]
        .iter()
        .any(|hay| hay.to_lowercase().contains(&needle))
}

/// Indexes of the alerts the list shows: severity first, newest first.
pub(super) fn visible(alerts: &[Alert], state: &UiState) -> Vec<usize> {
    let mut order: Vec<usize> = (0..alerts.len())
        .filter(|at| matches(&alerts[*at], state))
        .collect();
    order.sort_by(|a, b| {
        let (x, y) = (&alerts[*a], &alerts[*b]);
        x.state
            .is_dismissed()
            .cmp(&y.state.is_dismissed())
            .then(y.severity.cmp(&x.severity))
            .then(y.last_seen.cmp(&x.last_seen))
    });
    order
}

/// Counts for the toolbar: what is open, by severity.
pub(super) fn counts(alerts: &[Alert]) -> Counts {
    let mut counts = Counts::default();
    for alert in alerts {
        if alert.state.is_dismissed() {
            counts.dismissed += 1;
            continue;
        }
        match alert.severity {
            super::Severity::High => counts.high += 1,
            super::Severity::Medium => counts.medium += 1,
            super::Severity::Low => counts.low += 1,
            super::Severity::Info => counts.info += 1,
        }
        counts.new += usize::from(alert.state == super::AlertState::New);
    }
    counts
}

fn move_selection(
    alerts: &[Alert],
    order: &[usize],
    from: Option<AlertId>,
    down: bool,
) -> Option<AlertId> {
    let at = from.and_then(|id| order.iter().position(|i| alerts[*i].id == id));
    let next = match (at, down) {
        (None, _) => 0,
        (Some(at), true) => (at + 1).min(order.len().saturating_sub(1)),
        (Some(at), false) => at.saturating_sub(1),
    };
    order.get(next).map(|i| alerts[*i].id)
}

/// Up/Down move, Enter opens the app, Delete dismisses.
fn keys(app: &mut SweepLoomApp, ui: &egui::Ui, order: &[usize]) -> Option<Act> {
    let busy =
        app.inspect.is_open() || crate::netview::node_open(app) || ui.ctx().wants_keyboard_input();
    if busy || order.is_empty() {
        return None;
    }
    let (down, up, enter, delete) = ui.input_mut(|input| {
        let mut take = |key| input.consume_key(Modifiers::NONE, key);
        (
            take(Key::ArrowDown),
            take(Key::ArrowUp),
            take(Key::Enter),
            take(Key::Delete),
        )
    });
    if down || up {
        let id = move_selection(app.watch.alerts(), order, app.watch.selected(), down)?;
        app.watch.ui.reveal = true;
        return Some(Act::Select(id));
    }
    let alert = app.watch.selected().and_then(|id| app.watch.alert(id))?;
    if enter {
        return live_process(app, alert).map(Act::Inspect);
    }
    (delete && !alert.state.is_dismissed()).then_some(Act::Dismiss(alert.id))
}

/// A process of the alert that was running at Watch's own last sample.
///
/// `app.snapshot` is only refreshed by Full samples, so it is stale (or empty
/// in the tray) on this screen. Shot fixtures have no Watch sample and fall
/// back to the app snapshot.
pub(super) fn live_process(
    app: &SweepLoomApp,
    alert: &Alert,
) -> Option<sweeploom_core::ProcessKey> {
    let fixture = app.watch.fake.then_some(app.snapshot.as_ref()).flatten();
    alert.procs.iter().copied().find(|key| match fixture {
        Some(snapshot) => snapshot.processes.iter().any(|p| p.key == *key),
        None => app.watch.is_running(*key),
    })
}

fn empty(ui: &mut egui::Ui, any: bool) -> Option<Act> {
    let mut act = None;
    widgets::card(ui, |ui| {
        ui.add_space(theme::SM);
        if any {
            ui.label(
                RichText::new("No alerts match these filters")
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(theme::XS);
            widgets::caption(ui, "Change the severity, the kind or the search above.");
        } else {
            ui.label(RichText::new("No alerts").size(15.5).strong());
            ui.add_space(theme::XS);
            widgets::caption(
                ui,
                "Watch checks traffic, apps and sensitive files while SweepLoom is open. \
                 No alert does not mean safe.",
            );
            ui.add_space(theme::SM);
            if widgets::pointer(ui.link("See what Watch can see \u{203a}")).clicked() {
                act = Some(Act::Rules);
            }
        }
        ui.add_space(theme::SM);
    });
    act
}

/// The agent session that started the alert's process, as the Sessions
/// screen knows it: the session holding the anchor, else one holding the
/// alert's own process.
pub(super) fn session_of(app: &SweepLoomApp, alert: &Alert) -> Option<sweeploom_core::SessionId> {
    let origin = alert
        .origin
        .as_ref()
        .filter(|origin| !origin.tool.is_empty())?;
    let anchor = origin.key();
    let holds = |session: &&sweeploom_core::LiveSession, key: &sweeploom_core::ProcessKey| {
        session.processes.contains(key)
    };
    (app.sessions.iter().find(|s| holds(s, &anchor)))
        .or_else(|| {
            let mut sessions = app.sessions.iter();
            sessions.find(|s| alert.procs.iter().any(|key| holds(s, key)))
        })
        .map(|session| session.id)
}

fn block(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32, items: &[Item]) -> Option<Act> {
    let now = SystemTime::now();
    let width = ui.available_width();
    let split = width >= SPLIT_W;
    let selected = app.watch.selected().and_then(|id| app.watch.alert(id));
    let any = !app.watch.alerts().is_empty();
    if items.is_empty() && !(split && selected.is_some()) {
        return empty(ui, any);
    }
    let live = selected.and_then(|alert| live_process(app, alert));
    let env = Env {
        home: &app.locations.home,
        now,
        live,
        back: !split,
        session: selected.and_then(|alert| session_of(app, alert)),
    };
    let detail_only = !split && app.watch.ui.detail && selected.is_some();
    let list_w = if split {
        width - DETAIL_W - theme::MD
    } else {
        width
    };
    let alerts = app.watch.alerts();
    let mut act = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::MD;
        if let (true, Some(alert)) = (detail_only, selected) {
            act = ui_detail::show(ui, alert, &env, vec2(width, height));
            return;
        }
        let list_size = vec2(list_w, height);
        let top_down = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(list_size, top_down, |ui| {
            let reveal = app.watch.ui.reveal;
            let id = app.watch.selected();
            act = ui_list::draw(ui, alerts, items, id, reveal, now, &app.locations.home)
                .or(act.take());
        });
        if split {
            let size = vec2(DETAIL_W, height);
            match selected {
                Some(alert) => act = ui_detail::show(ui, alert, &env, size).or(act.take()),
                None => ui_detail::hint(ui, size),
            }
        }
    });
    act
}

/// The lines of the list for the filters and the Agent activity setting. A
/// selection that is about to be revealed opens its group first.
pub(super) fn list_items(app: &mut SweepLoomApp) -> Vec<Item> {
    let mode = app.prefs.watch_agents;
    let reveal = (app.watch.ui.reveal)
        .then(|| app.watch.selected().and_then(|id| app.watch.alert(id)))
        .flatten()
        .and_then(|alert| ui_groups::group_key(alert, mode));
    if let Some(key) = reveal {
        app.watch.ui.open_groups.insert(key);
    }
    let alerts = app.watch.alerts();
    let (order, hidden) = ui_groups::quiet(alerts, visible(alerts, &app.watch.ui), mode);
    let opts = ui_groups::ListOpts {
        mode,
        open: &app.watch.ui.open_groups,
        hidden,
        home: &app.locations.home,
    };
    ui_groups::items(alerts, &order, &opts)
}

/// The Alerts tab.
pub(super) fn show(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        crate::edition::full_only(
            ui,
            "Watch needs the full edition",
            "The App Store edition can only see SweepLoom itself, so it cannot watch other \
             apps' traffic or file access. The full edition checks connections, apps and \
             sensitive files on this Mac, locally.",
        );
        return;
    }
    let counts = counts(app.watch.alerts());
    if ui_toolbar::draw(ui, &mut app.watch.ui, &counts) {
        app.watch.mark_all_seen();
    }
    ui.add_space(theme::XS);
    let line = coverage(app);
    ui.allocate_ui(vec2(ui.available_width(), 18.0), |ui| {
        ui.add(
            egui::Label::new(RichText::new(&line).size(12.0).color(theme::muted(ui))).truncate(),
        )
        .on_hover_text(&line);
    });
    ui.add_space(theme::SM);
    let items = list_items(app);
    let shown: Vec<usize> = items.iter().filter_map(Item::alert).collect();
    let from_keys = keys(app, ui, &shown);
    let from_block = fit::trailing(ui, 0.0, |ui, _| {
        let height = ui.available_height();
        block(app, ui, height, &items)
    });
    app.watch.ui.reveal = false;
    if let Some(act) = from_keys.or(from_block) {
        ui_act::apply(app, ui.ctx(), act);
    }
}
