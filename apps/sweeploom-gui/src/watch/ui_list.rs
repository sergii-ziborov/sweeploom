//! The alert list: severity groups, one painted row per alert, and
//! collapsible rows for agent sessions and known-app polls.

use std::path::Path;
use std::time::SystemTime;

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2,
};

use super::types::{Alert, AlertId, AlertState};
pub(super) use super::ui_groups::Item;
use super::ui_groups::{Group, POLL};
use super::ui_parts::{age, dot};
use super::ui_state::Act;
use crate::theme::{self, Tone};

/// Height of a group header.
pub(super) const HEAD_H: f32 = 28.0;
/// Height of an alert row.
pub(super) const ROW_H: f32 = 46.0;
/// Below this list width the rule-id chip is dropped (it stays in the tooltip).
const CHIP_MIN_W: f32 = 540.0;
/// How far an alert under an open group is indented.
const INDENT: f32 = 22.0;

fn height(item: &Item) -> f32 {
    match item {
        Item::Head(..) => HEAD_H,
        Item::Row(_) | Item::Child(_) | Item::Group(_) => ROW_H,
    }
}

fn text_in(ui: &mut egui::Ui, rect: Rect, text: RichText) {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.add(egui::Label::new(text).truncate().selectable(false));
        },
    );
}

fn head(ui: &mut egui::Ui, rect: Rect, label: &str, tone: Tone) {
    let color = theme::tone(ui, tone);
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.bottom() - 6.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(12.0),
        color,
    );
}

/// Right-aligned text; returns its left edge.
fn right_text(ui: &egui::Ui, right: f32, y: f32, text: String, width: f32) -> f32 {
    ui.painter().text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        text,
        FontId::proportional(12.5),
        theme::muted(ui),
    );
    right - width
}

/// Hover and selection fill of a row.
fn fill(ui: &egui::Ui, rect: Rect, selected: bool, hovered: bool) {
    let inset = theme::inset(ui);
    let fill = if selected {
        inset
    } else if hovered {
        theme::lerp(egui::Color32::TRANSPARENT, inset, 0.6)
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect.shrink2(vec2(2.0, 1.0)), 6.0, fill);
}

/// Title and subtitle between `left` and `right`.
fn two_lines(ui: &mut egui::Ui, rect: Rect, left: f32, right: f32, title: RichText, sub: String) {
    let right = right.max(left + 80.0);
    let top = Rect::from_min_max(pos2(left, rect.top() + 6.0), pos2(right, rect.top() + 25.0));
    text_in(ui, top, title);
    let low = Rect::from_min_max(
        pos2(left, rect.top() + 25.0),
        pos2(right, rect.top() + 42.0),
    );
    text_in(
        ui,
        low,
        RichText::new(sub).size(12.0).color(theme::muted(ui)),
    );
}

struct Row<'a> {
    alert: &'a Alert,
    selected: bool,
    now: SystemTime,
    home: &'a Path,
    chip: bool,
    /// Listed under an open group: indented, and the group names the session.
    child: bool,
}

fn rule_chip(ui: &egui::Ui, id: &str, right: f32, y: f32, selected: bool) -> f32 {
    let color = theme::muted(ui);
    let galley = (ui.painter()).layout_no_wrap(id.to_owned(), FontId::proportional(12.0), color);
    let width = galley.size().x + 16.0;
    let chip = Rect::from_center_size(pos2(right - 12.0 - width / 2.0, y), vec2(width, 20.0));
    let fill = if selected {
        theme::card_fill(ui)
    } else {
        theme::inset(ui)
    };
    ui.painter().rect_filled(chip, theme::RADIUS as f32, fill);
    let at = pos2(chip.left() + 8.0, y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    chip.left()
}

fn row(ui: &mut egui::Ui, rect: Rect, ctx: &Row) -> egui::Response {
    let alert = ctx.alert;
    let response = ui.interact(rect, ui.id().with(("row", alert.id.0)), Sense::click());
    fill(ui, rect, ctx.selected, response.hovered());
    let dismissed = alert.state.is_dismissed();
    let tone = if dismissed {
        Tone::Muted
    } else {
        alert.severity.tone()
    };
    let indent = if ctx.child { INDENT } else { 0.0 };
    let dot_at = pos2(rect.left() + 20.0 + indent, rect.top() + 17.0);
    dot(
        ui.painter(),
        dot_at,
        theme::tone(ui, tone),
        alert.state == AlertState::New,
    );
    let y = rect.center().y;
    let mut left_edge = right_text(
        ui,
        rect.right() - 14.0,
        y,
        age(ctx.now, alert.last_seen),
        34.0,
    );
    let times = format!("\u{d7}{}", alert.count);
    left_edge = right_text(ui, left_edge - 4.0, y, times, 28.0);
    if ctx.chip {
        left_edge = rule_chip(ui, alert.rule.id, left_edge, y, ctx.selected);
    }
    let title_color = if dismissed {
        theme::muted(ui)
    } else {
        ui.visuals().text_color()
    };
    let title = RichText::new(&alert.title)
        .size(13.5)
        .strong()
        .color(title_color);
    let exe = alert.actor.exe.as_deref().map_or_else(
        || alert.actor.name.clone(),
        |exe| crate::format::tilde(exe, ctx.home),
    );
    // Outside a group the session that started it is the most useful line.
    let origin = (alert.origin.as_ref())
        .filter(|origin| !ctx.child && !origin.tool.is_empty())
        .map(|origin| origin.chip(ctx.home));
    let sub = origin.unwrap_or(exe);
    let left = rect.left() + 38.0 + indent;
    two_lines(ui, rect, left, left_edge - 12.0, title, sub);
    crate::widgets::pointer(response)
}

fn group_row(
    ui: &mut egui::Ui,
    rect: Rect,
    group: &Group,
    alerts: &[Alert],
    now: SystemTime,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(("group", &group.key)), Sense::click());
    fill(ui, rect, false, response.hovered());
    let color = theme::muted(ui);
    // A painted disclosure triangle: the UI font has no arrow glyphs.
    let c = pos2(rect.left() + 20.0, rect.top() + 17.0);
    let points = if group.open {
        vec![
            pos2(c.x - 5.0, c.y - 3.0),
            pos2(c.x + 5.0, c.y - 3.0),
            pos2(c.x, c.y + 4.0),
        ]
    } else {
        vec![
            pos2(c.x - 3.0, c.y - 5.0),
            pos2(c.x + 4.0, c.y),
            pos2(c.x - 3.0, c.y + 5.0),
        ]
    };
    let stroke = egui::Stroke::NONE;
    ui.painter()
        .add(egui::Shape::convex_polygon(points, color, stroke));
    let members = group.members.iter().map(|at| &alerts[*at]);
    let latest = members.clone().map(|alert| alert.last_seen).max();
    let events: u32 = members.map(|alert| alert.count).sum();
    let y = rect.center().y;
    let mut left_edge = rect.right() - 14.0;
    if let Some(latest) = latest {
        left_edge = right_text(ui, left_edge, y, age(now, latest), 34.0);
    }
    left_edge = right_text(ui, left_edge - 4.0, y, format!("\u{d7}{events}"), 34.0);
    let tone = if group.key == POLL {
        Tone::Info
    } else {
        Tone::Muted
    };
    let title = RichText::new(&group.title)
        .size(13.5)
        .strong()
        .color(theme::tone(ui, tone));
    two_lines(
        ui,
        rect,
        rect.left() + 38.0,
        left_edge - 12.0,
        title,
        group.sub.clone(),
    );
    let verb = if group.open { "Hide" } else { "Show" };
    crate::widgets::pointer(response).on_hover_text(format!("{verb} the alerts of this group"))
}

/// Draw the list. Returns what the user clicked.
pub(super) fn draw(
    ui: &mut egui::Ui,
    alerts: &[Alert],
    items: &[Item],
    selected: Option<AlertId>,
    reveal: bool,
    now: SystemTime,
    home: &Path,
) -> Option<Act> {
    let total: f32 = items.iter().map(height).sum::<f32>() + 8.0;
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt("watch-list")
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, view| {
            let width = ui.available_width();
            let (area, _) = ui.allocate_exact_size(vec2(width, total), Sense::hover());
            let chip = width >= CHIP_MIN_W;
            let mut y = 0.0;
            for item in items {
                let h = height(item);
                let rect = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(width, h));
                y += h;
                if let (true, Some(at)) = (reveal, item.alert())
                    && Some(alerts[at].id) == selected
                {
                    ui.scroll_to_rect(rect, None);
                }
                if rect.bottom() - area.top() < view.min.y || rect.top() - area.top() > view.max.y {
                    continue;
                }
                match item {
                    Item::Head(label, tone) => head(ui, rect, label, *tone),
                    Item::Group(group) => {
                        if group_row(ui, rect, group, alerts, now).clicked() {
                            act = Some(Act::Toggle(group.key.clone()));
                        }
                    }
                    Item::Row(at) | Item::Child(at) => {
                        let alert = &alerts[*at];
                        let ctx = Row {
                            alert,
                            selected: Some(alert.id) == selected,
                            now,
                            home,
                            chip,
                            child: matches!(item, Item::Child(_)),
                        };
                        let response = row(ui, rect, &ctx)
                            .on_hover_text(format!("{}\n{}", alert.title, alert.rule.id));
                        if response.clicked() {
                            act = Some(Act::Select(alert.id));
                        }
                    }
                }
            }
        });
    act
}
