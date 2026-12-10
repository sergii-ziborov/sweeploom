//! The alert list: severity groups, one painted row per alert.

use std::path::Path;
use std::time::SystemTime;

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2,
};

use super::types::{Alert, AlertId, AlertState, Severity};
use super::ui_parts::{age, dot, sev_label};
use super::ui_state::Act;
use crate::theme::{self, Tone};

/// Height of a group header.
pub(super) const HEAD_H: f32 = 28.0;
/// Height of an alert row.
pub(super) const ROW_H: f32 = 46.0;
/// Below this list width the rule-id chip is dropped (it stays in the tooltip).
const CHIP_MIN_W: f32 = 540.0;

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// A group title: "HIGH \u{b7} 2".
    Head(String, Tone),
    /// An alert, by position in the book.
    Row(usize),
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            Self::Head(..) => HEAD_H,
            Self::Row(_) => ROW_H,
        }
    }
}

/// Group `order` (indexes into `alerts`, sorted) under severity headers;
/// dismissed alerts come last under their own header.
pub(super) fn items(alerts: &[Alert], order: &[usize]) -> Vec<Item> {
    let mut out = Vec::new();
    let mut group = |label: String, tone: Tone, picks: Vec<usize>| {
        if picks.is_empty() {
            return;
        }
        out.push(Item::Head(format!("{label} \u{b7} {}", picks.len()), tone));
        out.extend(picks.into_iter().map(Item::Row));
    };
    for severity in [Severity::High, Severity::Medium, Severity::Low] {
        let picks = order
            .iter()
            .copied()
            .filter(|at| {
                let alert = &alerts[*at];
                !alert.state.is_dismissed() && alert.severity == severity
            })
            .collect();
        group(sev_label(severity).to_uppercase(), severity.tone(), picks);
    }
    let gone = order
        .iter()
        .copied()
        .filter(|at| alerts[*at].state.is_dismissed())
        .collect();
    group("DISMISSED".to_owned(), Tone::Muted, gone);
    out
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

struct Row<'a> {
    alert: &'a Alert,
    selected: bool,
    now: SystemTime,
    home: &'a Path,
    chip: bool,
}

fn row(ui: &mut egui::Ui, rect: Rect, ctx: &Row) -> egui::Response {
    let alert = ctx.alert;
    let response = ui.interact(rect, ui.id().with(("row", alert.id.0)), Sense::click());
    let inset = theme::inset(ui);
    let fill = if ctx.selected {
        inset
    } else if response.hovered() {
        theme::lerp(egui::Color32::TRANSPARENT, inset, 0.6)
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect.shrink2(vec2(2.0, 1.0)), 6.0, fill);
    let dismissed = alert.state.is_dismissed();
    let tone = if dismissed {
        Tone::Muted
    } else {
        alert.severity.tone()
    };
    dot(
        ui.painter(),
        pos2(rect.left() + 20.0, rect.top() + 17.0),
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
    left_edge = right_text(
        ui,
        left_edge - 4.0,
        y,
        format!("\u{d7}{}", alert.count),
        28.0,
    );
    if ctx.chip {
        let color = theme::muted(ui);
        let galley = ui.painter().layout_no_wrap(
            alert.rule.id.to_owned(),
            FontId::proportional(12.0),
            color,
        );
        let chip = Rect::from_center_size(
            pos2(left_edge - 12.0 - (galley.size().x + 16.0) / 2.0, y),
            vec2(galley.size().x + 16.0, 20.0),
        );
        let chip_fill = if ctx.selected {
            theme::card_fill(ui)
        } else {
            inset
        };
        ui.painter()
            .rect_filled(chip, theme::RADIUS as f32, chip_fill);
        ui.painter().galley(
            pos2(chip.left() + 8.0, y - galley.size().y / 2.0),
            galley,
            color,
        );
        left_edge = chip.left();
    }
    let right = (left_edge - 12.0).max(rect.left() + 120.0);
    let title_color = if dismissed {
        theme::muted(ui)
    } else {
        ui.visuals().text_color()
    };
    let title = RichText::new(&alert.title)
        .size(13.5)
        .strong()
        .color(title_color);
    text_in(
        ui,
        Rect::from_min_max(
            pos2(rect.left() + 38.0, rect.top() + 6.0),
            pos2(right, rect.top() + 25.0),
        ),
        title,
    );
    let sub = alert.actor.exe.as_deref().map_or_else(
        || alert.actor.name.clone(),
        |exe| crate::format::tilde(exe, ctx.home),
    );
    text_in(
        ui,
        Rect::from_min_max(
            pos2(rect.left() + 38.0, rect.top() + 25.0),
            pos2(right, rect.top() + 42.0),
        ),
        RichText::new(sub).size(12.0).color(theme::muted(ui)),
    );
    crate::widgets::pointer(response)
}

/// Draw the list. Returns the alert the user clicked.
pub(super) fn draw(
    ui: &mut egui::Ui,
    alerts: &[Alert],
    items: &[Item],
    selected: Option<AlertId>,
    reveal: bool,
    now: SystemTime,
    home: &Path,
) -> Option<Act> {
    let total: f32 = items.iter().map(Item::height).sum::<f32>() + 8.0;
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
                let h = item.height();
                let rect = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(width, h));
                y += h;
                if let (true, Item::Row(at)) = (reveal, item)
                    && Some(alerts[*at].id) == selected
                {
                    ui.scroll_to_rect(rect, None);
                }
                if rect.bottom() - area.top() < view.min.y || rect.top() - area.top() > view.max.y {
                    continue;
                }
                match item {
                    Item::Head(label, tone) => head(ui, rect, label, *tone),
                    Item::Row(at) => {
                        let alert = &alerts[*at];
                        let ctx = Row {
                            alert,
                            selected: Some(alert.id) == selected,
                            now,
                            home,
                            chip,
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
