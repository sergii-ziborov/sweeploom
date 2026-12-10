//! The node modal's header: icon, title, kind chip, subtitle and the close button.

use eframe::egui::{self, Align, Id, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2};

use super::node::{NodeAction, NodeRef};
use super::node_modal::{PAD, View};
use super::node_text;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;
use crate::widgets;
pub(super) fn header(
    ui: &mut egui::Ui,
    rect: Rect,
    view: &View<'_>,
    actions: &mut Vec<NodeAction>,
) {
    let inner = rect.shrink2(vec2(PAD, 0.0));
    let mid = rect.center().y;
    let close = Rect::from_center_size(pos2(inner.right() - 14.0, mid), vec2(28.0, 28.0));
    if close_button(ui, close).clicked() {
        actions.push(NodeAction::Close);
    }
    icon(
        ui,
        Rect::from_center_size(pos2(inner.left() + 18.0, mid), vec2(36.0, 36.0)),
        view,
    );
    let text = Rect::from_min_max(
        pos2(inner.left() + 50.0, mid - 24.0),
        pos2(close.left() - 12.0, mid + 24.0),
    );
    let mut column = ui.new_child(
        UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
    );
    column.spacing_mut().item_spacing.y = 3.0;
    let facts = &view.cooked.facts;
    column.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        let chip = node_text::kind(&view.open.node);
        ui.scope(|ui| {
            ui.set_max_width((text.width() - 120.0).max(120.0));
            ui.add(
                egui::Label::new(RichText::new(&facts.title).size(17.0).strong())
                    .truncate()
                    .selectable(false),
            );
        });
        widgets::pill(ui, chip, theme::Tone::Neutral);
    });
    column.add(
        egui::Label::new(
            RichText::new(node_text::subtitle(&view.open.node, facts))
                .size(12.5)
                .color(theme::muted(&column)),
        )
        .truncate()
        .selectable(false),
    );
}

/// App icon from the system, or a glyph on a soft tile.
fn icon(ui: &mut egui::Ui, rect: Rect, view: &View<'_>) {
    let glyph = match &view.open.node {
        // A link wears the icon of its app.
        NodeRef::App { name, rep } => {
            app_icon(ui, rect, view, name, Some(*rep));
            return;
        }
        NodeRef::Link { app, rep, .. } => {
            app_icon(ui, rect, view, app, *rep);
            return;
        }
        NodeRef::Service { .. } => Glyph::Tab(TabGlyph::Antenna),
        NodeRef::Dest { .. } => Glyph::Network,
        NodeRef::Other { .. } => Glyph::Tab(TabGlyph::Legend),
    };
    ui.painter().rect_filled(rect, 10.0, theme::inset(ui));
    let size = rect.shrink(9.0);
    icons::paint(ui.painter(), glyph, size, theme::accent());
}

fn app_icon(
    ui: &mut egui::Ui,
    rect: Rect,
    view: &View<'_>,
    name: &str,
    rep: Option<sweeploom_core::ProcessKey>,
) {
    let path = rep.and_then(|rep| view.net.icon(rep));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink(4.0)));
    crate::brand::show_marked(&mut child, name, None, path.as_deref(), 28.0);
}

fn close_button(ui: &mut egui::Ui, rect: Rect) -> egui::Response {
    let response = ui.interact(rect, Id::new("node-close"), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::inset(ui));
    }
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        theme::muted(ui)
    };
    let glyph = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
    icons::paint(ui.painter(), Glyph::Tab(TabGlyph::Close), glyph, color);
    widgets::pointer(response).on_hover_text("Close (Esc)")
}
