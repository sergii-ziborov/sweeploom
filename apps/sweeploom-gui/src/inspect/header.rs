//! Modal header: icon, title and chips on the left; session link, scope and
//! close on the right. 64 px tall.

use eframe::egui::{
    self, Align, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, pos2, vec2,
};

use super::header_model::HeaderModel;
use super::scope;
use super::{Action, Scope, Subject};
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;
use crate::widgets;

/// Height of the header strip.
pub(super) const HEIGHT: f32 = 64.0;

/// Paint the header into `rect` (64 px tall).
pub(super) fn draw(ui: &mut egui::Ui, rect: Rect, model: &HeaderModel, actions: &mut Vec<Action>) {
    let inner = rect.shrink2(vec2(20.0, 0.0));
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    right_cluster(&mut end, model, actions);
    let edge = (end.min_rect().left() - theme::MD).max(inner.left() + 160.0);
    let left = Rect::from_min_max(inner.min, pos2(edge, inner.bottom()));
    let mut start = ui.new_child(
        UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Center)),
    );
    start.set_clip_rect(left.expand2(vec2(0.0, 4.0)));
    left_cluster(&mut start, model, left, actions);
}

fn right_cluster(ui: &mut egui::Ui, model: &HeaderModel, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.x = theme::SM;
    if close_button(ui).clicked() {
        actions.push(Action::Close);
    }
    ui.add_space(theme::XS);
    if let Some((scope, members)) = &model.combo
        && let Some(next) = scope::combo(ui, *scope, members)
    {
        actions.push(Action::Scope(next));
    }
    if let Some(link) = &model.part_of
        && let Some(key) = model.target
        && link_chip(ui, &format!("Part of session {} ›", link.title)).clicked()
    {
        actions.push(Action::Subject(Subject::Session(link.id), Scope::One(key)));
    }
}

fn left_cluster(ui: &mut egui::Ui, model: &HeaderModel, area: Rect, actions: &mut Vec<Action>) {
    let mid = area.center().y;
    let mut icon = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
        pos2(area.left(), mid - 16.0),
        vec2(32.0, 32.0),
    )));
    let mark = &model.icon;
    crate::brand::show_marked(
        &mut icon,
        &mark.title,
        mark.kind,
        mark.path.as_deref(),
        32.0,
    );
    let text = Rect::from_min_max(
        pos2(area.left() + 44.0, mid - 24.0),
        pos2(area.right(), mid + 24.0),
    );
    let mut column = ui.new_child(
        UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
    );
    column.spacing_mut().item_spacing.y = 3.0;
    column.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        title_row(ui, model, area.width(), actions);
    });
    column.add(
        egui::Label::new(
            RichText::new(&model.subtitle)
                .size(12.5)
                .color(theme::muted(&column)),
        )
        .truncate()
        .selectable(false),
    );
}
fn title_row(ui: &mut egui::Ui, model: &HeaderModel, width: f32, actions: &mut Vec<Action>) {
    if let Some(crumb) = &model.crumb {
        let link = egui::Label::new(
            RichText::new(crumb)
                .size(18.0)
                .color(super::parts::link_color(ui)),
        )
        .sense(Sense::click());
        if widgets::pointer(ui.add(link))
            .on_hover_text("Back to the whole session")
            .clicked()
        {
            actions.push(Action::Scope(Scope::All));
        }
        ui.label(RichText::new("›").size(18.0).color(theme::muted(ui)));
    }
    let room = (width - 32.0 - 24.0 - 250.0).max(120.0);
    ui.scope(|ui| {
        ui.set_max_width(room);
        ui.add(
            egui::Label::new(RichText::new(&model.title).size(18.0).strong())
                .truncate()
                .selectable(false),
        );
    });
    if let Some(pid) = model.pid {
        ui.label(
            RichText::new(format!("pid {pid}"))
                .size(13.0)
                .color(theme::muted(ui)),
        );
    }
    for (text, tone) in &model.chips {
        widgets::pill(ui, text, *tone);
    }
    if let Some(status) = model.status {
        widgets::status_pill(ui, status);
    }
}

fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::inset(ui));
    }
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        theme::muted(ui)
    };
    icons::paint(
        ui.painter(),
        Glyph::Tab(TabGlyph::Close),
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        color,
    );
    widgets::pointer(response).on_hover_text("Close (Esc)")
}

fn link_chip(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.5),
        super::parts::link_color(ui),
    );
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    ui.painter().rect_filled(rect, 12.0, theme::inset(ui));
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0_f32, theme::accent()),
            StrokeKind::Inside,
        );
    }
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        super::parts::link_color(ui),
    );
    widgets::pointer(response)
}
