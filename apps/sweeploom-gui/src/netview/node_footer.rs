//! The node modal's footer: the main button, the others, Close, and what Enter does.

use eframe::egui::{self, Align, Layout, Rect, UiBuilder, pos2, vec2};

use super::flow_filter::term;
use super::node::{NodeAction, NodeRef};
use super::node_link as link;
use super::node_modal::{PAD, View, copied};
use super::node_rows;
use crate::theme;
use crate::widgets;
/// The main button of the footer and what Enter does.
pub(super) fn primary(view: &View<'_>) -> Option<(&'static str, NodeAction)> {
    let show = |text: String| ("Show these connections", NodeAction::Show(text));
    match &view.open.node {
        NodeRef::App { name, rep } => {
            if crate::edition::STORE {
                return Some(show(filter(view, name)));
            }
            Some(("Inspect app", NodeAction::InspectApp(*rep)))
        }
        NodeRef::Service { label } => Some(show(term(label))),
        NodeRef::Dest { group } => Some(show(term(group))),
        NodeRef::Link {
            app,
            single,
            service,
            dest,
            ..
        } => {
            let text = link::filter(app, *single, service, dest.as_deref(), &view.cooked.facts);
            Some(("Show in Flows", NodeAction::Show(text)))
        }
        NodeRef::Other { .. } => None,
    }
}

/// The filter an app's connections are shown with: its pid when it is one
/// process, else its quoted name.
pub(super) fn filter(view: &View<'_>, name: &str) -> String {
    match view.cooked.facts.members.as_slice() {
        [only] => format!("pid:{}", only.pid),
        _ => term(name),
    }
}

pub(super) fn footer(
    ui: &mut egui::Ui,
    rect: Rect,
    view: &View<'_>,
    actions: &mut Vec<NodeAction>,
) {
    let inner = rect.shrink2(vec2(PAD, 0.0));
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if widgets::button(&mut end, "Close", true)
        .on_hover_text("Esc")
        .clicked()
    {
        actions.push(NodeAction::Close);
    }
    let room = Rect::from_min_max(
        inner.min,
        pos2(end.min_rect().left() - theme::MD, inner.bottom()),
    );
    let mut start = ui.new_child(
        UiBuilder::new()
            .max_rect(room)
            .layout(Layout::left_to_right(Align::Center)),
    );
    start.spacing_mut().item_spacing.x = theme::SM;
    buttons(&mut start, view, actions);
}

fn buttons(ui: &mut egui::Ui, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let facts = &view.cooked.facts;
    let node = &view.open.node;
    let main = primary(view);
    if let Some((text, action)) = main
        && widgets::primary_button(ui, text)
            .on_hover_text("Enter")
            .clicked()
    {
        actions.push(action);
    }
    // The app's own connections are the second button next to Inspect app.
    if let NodeRef::App { name, .. } = node
        && !crate::edition::STORE
        && widgets::button(ui, "Show these connections", true).clicked()
    {
        actions.push(NodeAction::Show(filter(view, name)));
    }
    if matches!(node, NodeRef::Dest { .. }) && !facts.addresses.is_empty() {
        let text = if facts.addresses.len() == 1 {
            "Copy address"
        } else {
            "Copy addresses"
        };
        let all: Vec<String> = facts.addresses.iter().map(ToString::to_string).collect();
        if widgets::button(ui, text, true).clicked() {
            actions.push(NodeAction::Copy(all.join("\n")));
        }
    }
    let label = if copied(ui.ctx(), view.open.serial) {
        "Copied"
    } else {
        "Copy"
    };
    if widgets::button(ui, label, true)
        .on_hover_text("Copy these facts as text")
        .clicked()
    {
        actions.push(NodeAction::Copy(node_rows::copy_text(
            view.net, node, facts,
        )));
    }
}
