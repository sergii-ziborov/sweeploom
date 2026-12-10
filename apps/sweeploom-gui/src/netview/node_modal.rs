//! The node modal's frame: surface, size, header, tabs, footer and keys. The
//! surface copies the Inspector's tokens so the two read as one family.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Id, Key, Layout, Modifiers, Rect, ScrollArea, Sense,
    Shadow, UiBuilder, vec2,
};

use super::ctx::NetCtx;
use super::node::{COPIED_FOR, Cooked, NodeAction, NodeOpen, NodeRef, NodeTab};
use super::node_body;
use super::node_conn::connections;
use super::node_footer::{footer, primary};
use super::node_header::header;
use super::node_lists::alerts;
use crate::theme;
use crate::widgets::{self, TAB_BAR_HEIGHT, TabSpec};

const FADE_S: f32 = 0.12;
pub(super) const PAD: f32 = 20.0;
const HEADER_H: f32 = 64.0;
const FOOTER_H: f32 = 48.0;

/// Everything one frame of the modal reads.
pub(super) struct View<'a> {
    pub open: &'a NodeOpen,
    pub net: &'a NetCtx<'a>,
    pub cooked: &'a Cooked,
    /// Time between samples, for the Connections caption.
    pub cadence: Duration,
    /// The Inspector is open underneath.
    pub over_inspector: bool,
}

/// Width and height from the window: 60 % by 86 %, within 560-760 by 480-680,
/// and never larger than the window less 16.
pub(super) fn size_for(screen: egui::Vec2) -> egui::Vec2 {
    vec2(
        (screen.x * 0.6).clamp(560.0, 760.0).min(screen.x - 16.0),
        (screen.y * 0.86).clamp(480.0, 680.0).min(screen.y - 16.0),
    )
}

fn backdrop(ctx: &egui::Context, fade: f32, over_inspector: bool) -> Color32 {
    let heavy = ctx.style().visuals.dark_mode || theme::is_cyber();
    // Over the Inspector a light veil keeps it readable.
    let alpha = match (over_inspector, heavy) {
        (true, _) => 60.0,
        (false, true) => 150.0,
        (false, false) => 90.0,
    };
    Color32::from_black_alpha((alpha * fade) as u8)
}

fn surface(ui: &egui::Ui) -> Frame {
    let dark = ui.visuals().dark_mode;
    Frame::new()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(CornerRadius::same(14))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 110 } else { 46 }),
        })
}

/// Remember that Copy just ran, so the button can say so for a moment.
pub(super) fn mark_copied(ctx: &egui::Context, serial: u64) {
    ctx.data_mut(|data| data.insert_temp(Id::new(("node-copied", serial)), Instant::now()));
}

pub(super) fn copied(ctx: &egui::Context, serial: u64) -> bool {
    let at = ctx.data(|data| data.get_temp::<Instant>(Id::new(("node-copied", serial))));
    let fresh = at.is_some_and(|at| at.elapsed() < COPIED_FOR);
    if fresh {
        ctx.request_repaint_after(COPIED_FOR);
    }
    fresh
}

/// Draw the modal; the actions it asks for come back.
pub(super) fn draw(ctx: &egui::Context, view: &View<'_>) -> Vec<NodeAction> {
    let mut actions = Vec::new();
    let size = size_for(ctx.content_rect().size());
    let fade = (view.open.opened_at.elapsed().as_secs_f32() / FADE_S).clamp(0.0, 1.0);
    if fade < 1.0 {
        ctx.request_repaint();
    }
    let modal = egui::Modal::new(Id::new("sweeploom-node"))
        .frame(Frame::NONE)
        .backdrop_color(backdrop(ctx, fade, view.over_inspector))
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            surface(ui).show(ui, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                content(ui, size, view, &mut actions);
            });
        });
    if fade < 1.0 {
        // Opened in the same frame as the Inspector, the order of two new modals is open: sit on top.
        ctx.move_to_top(modal.response.layer_id);
    }
    if modal.should_close() {
        actions.push(NodeAction::Close);
    }
    keys(ctx, view, &mut actions);
    actions
}

/// The tabs on offer. Alerts only exist with Watch and at least one alert.
fn tabs(view: &View<'_>) -> Vec<NodeTab> {
    let mut tabs = vec![NodeTab::Details, NodeTab::Connections];
    if view.net.watch.is_some() && !view.cooked.alerts.is_empty() {
        tabs.push(NodeTab::Alerts);
    }
    tabs
}

fn keys(ctx: &egui::Context, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let tabs = tabs(view);
    for (index, key) in [Key::Num1, Key::Num2, Key::Num3].into_iter().enumerate() {
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, key))
            && let Some(tab) = tabs.get(index)
        {
            actions.push(NodeAction::Tab(*tab));
        }
    }
    let enter = !ctx.wants_keyboard_input()
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
    if enter && let Some((_, action)) = primary(view) {
        actions.push(action);
    }
}

fn content(ui: &mut egui::Ui, size: egui::Vec2, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let (top, _) = ui.allocate_exact_size(vec2(size.x, HEADER_H), Sense::hover());
    header(ui, top, view, actions);
    hairline(ui, top.bottom());
    let (bar, _) = ui.allocate_exact_size(vec2(size.x, TAB_BAR_HEIGHT), Sense::hover());
    let tab = tab_strip(ui, bar, view, actions);
    let body = Rect::from_min_size(
        ui.cursor().min,
        vec2(size.x, size.y - HEADER_H - TAB_BAR_HEIGHT - FOOTER_H),
    );
    ui.allocate_rect(body, Sense::hover());
    body_of(ui, body, view, tab, actions);
    let (foot, _) = ui.allocate_exact_size(vec2(size.x, FOOTER_H), Sense::hover());
    hairline(ui, foot.top());
    footer(ui, foot, view, actions);
}

fn hairline(ui: &egui::Ui, y: f32) {
    let x = ui.min_rect().x_range();
    ui.painter().hline(x, y - 0.5, theme::card_stroke(ui));
}

/// Details, Connections and Alerts. Returns the tab being shown.
fn tab_strip(
    ui: &mut egui::Ui,
    bar: Rect,
    view: &View<'_>,
    actions: &mut Vec<NodeAction>,
) -> NodeTab {
    let available = tabs(view);
    let mut tab = if available.contains(&view.open.tab) {
        view.open.tab
    } else {
        NodeTab::Details
    };
    let facts = &view.cooked.facts;
    let specs: Vec<TabSpec<NodeTab>> = available
        .iter()
        .map(|key| {
            let (label, count) = match key {
                NodeTab::Details => ("Details", 0),
                NodeTab::Connections => ("Connections", facts.seen()),
                NodeTab::Alerts => ("Alerts", view.cooked.alerts.len()),
            };
            let mut spec = TabSpec::new(*key, label);
            spec.badge = (count > 0).then(|| count.to_string());
            spec
        })
        .collect();
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::top_down(Align::Min)),
    );
    if widgets::tab_bar(&mut child, &mut tab, &specs) {
        actions.push(NodeAction::Tab(tab));
    }
    tab
}

fn body_of(
    ui: &mut egui::Ui,
    body: Rect,
    view: &View<'_>,
    tab: NodeTab,
    actions: &mut Vec<NodeAction>,
) {
    let inner = body.shrink2(vec2(PAD, 14.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    if let Some(NodeRef::Other { label, .. }) = &view.open.back {
        node_body::back_link(&mut child, label, actions);
    }
    let other = matches!(view.open.node, NodeRef::Other { .. });
    match tab {
        // The list of an Other node scrolls by itself; the other Details
        // pages fit, and scroll only if a small window cannot hold them.
        NodeTab::Details if other => node_body::details(&mut child, view, actions),
        NodeTab::Details => {
            let out = ScrollArea::vertical()
                .id_salt(("node-details", view.open.serial))
                .auto_shrink([false, false])
                .show(&mut child, |ui| node_body::details(ui, view, actions));
            #[cfg(test)]
            record_spill(ui.ctx(), out.content_size.y - out.inner_rect.height());
            #[cfg(not(test))]
            let _ = out;
        }
        NodeTab::Connections => connections(&mut child, view, actions),
        NodeTab::Alerts => alerts(&mut child, view, actions),
    }
}

/// Tests read how far the Details page ran past its area (0 when it fits).
#[cfg(test)]
fn record_spill(ctx: &egui::Context, spill: f32) {
    ctx.data_mut(|data| data.insert_temp(Id::new("node-details-spill"), spill.max(0.0)));
}

/// How far the last Details page ran past its area, in points.
#[cfg(test)]
pub(super) fn details_spill(ctx: &egui::Context) -> f32 {
    ctx.data(|data| data.get_temp::<f32>(Id::new("node-details-spill")))
        .unwrap_or_default()
}
