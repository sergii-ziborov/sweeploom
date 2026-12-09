//! Underline tab bar with an optional glyph and badge per tab.
//!
//! Label 13.5 px, muted until selected, a 2 px accent underline that slides
//! between tabs, and badges in the header's pill style.

use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, WidgetInfo, WidgetType, pos2, vec2};

use super::pointer;
use crate::icons::{self, Glyph};
use crate::theme;

/// Height of the bar, hairline included.
pub const TAB_BAR_HEIGHT: f32 = 40.0;
const PAD_X: f32 = 10.0;
const GAP: f32 = 6.0;

/// One tab of a [`tab_bar`].
#[derive(Clone, Debug)]
pub struct TabSpec<T> {
    /// Value stored when the tab is picked.
    pub key: T,
    /// Label.
    pub label: String,
    /// Optional icon before the label.
    pub glyph: Option<Glyph>,
    /// Optional count or size after the label.
    pub badge: Option<String>,
}

impl<T> TabSpec<T> {
    /// A tab with only a label.
    #[must_use]
    pub fn new(key: T, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            glyph: None,
            badge: None,
        }
    }
}

/// Draw the bar. True when the selection changed.
pub fn tab_bar<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, tabs: &[TabSpec<T>]) -> bool {
    let bar_id = ui.id().with("tab-bar");
    let (bar, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), TAB_BAR_HEIGHT), Sense::hover());
    let line = theme::card_stroke(ui).color;
    ui.painter().hline(
        bar.x_range(),
        bar.bottom() - 0.5,
        Stroke::new(1.0_f32, line),
    );
    let mut changed = false;
    let mut chosen: Option<Rect> = None;
    let mut x = bar.left() + 10.0;
    for (index, tab) in tabs.iter().enumerate() {
        let selected = *value == tab.key;
        let (rect, response) = place(ui, tab, bar, x, bar_id.with(index));
        x = rect.right() + 2.0;
        paint_tab(ui, tab, rect, selected, response.hovered());
        if selected {
            chosen = Some(rect);
        }
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &tab.label)
        });
        if response.clicked() && !selected {
            *value = tab.key;
            changed = true;
        }
    }
    if let Some(rect) = chosen {
        slide(ui, bar_id, rect, bar.bottom());
    }
    changed
}

/// Width of a tab: padding, glyph, label, badge pill.
fn tab_width(ui: &egui::Ui, tab: &TabSpec<impl Sized>) -> f32 {
    let label = ui.painter().layout_no_wrap(
        tab.label.clone(),
        FontId::proportional(13.5),
        egui::Color32::WHITE,
    );
    let glyph = if tab.glyph.is_some() { 14.0 + GAP } else { 0.0 };
    let badge = tab.badge.as_ref().map_or(0.0, |text| {
        let galley = ui.painter().layout_no_wrap(
            text.clone(),
            FontId::proportional(11.0),
            egui::Color32::WHITE,
        );
        GAP + galley.size().x + 12.0
    });
    PAD_X * 2.0 + glyph + label.size().x + badge
}

fn place(
    ui: &mut egui::Ui,
    tab: &TabSpec<impl Sized>,
    bar: Rect,
    x: f32,
    id: egui::Id,
) -> (Rect, egui::Response) {
    let rect = Rect::from_min_size(
        pos2(x, bar.top()),
        vec2(tab_width(ui, tab), bar.height() - 1.0),
    );
    let response = pointer(ui.interact(rect, id, Sense::click()));
    (rect, response)
}

fn paint_tab(ui: &egui::Ui, tab: &TabSpec<impl Sized>, rect: Rect, selected: bool, hovered: bool) {
    let color = if selected || hovered {
        ui.visuals().strong_text_color()
    } else {
        theme::muted(ui)
    };
    let painter = ui.painter();
    let mut x = rect.left() + PAD_X;
    let mid = rect.center().y;
    if let Some(glyph) = tab.glyph {
        let icon_color = if selected { theme::accent() } else { color };
        let icon = Rect::from_center_size(pos2(x + 7.0, mid), vec2(14.0, 14.0));
        icons::paint(painter, glyph, icon, icon_color);
        x += 14.0 + GAP;
    }
    let label = painter.layout_no_wrap(tab.label.clone(), FontId::proportional(13.5), color);
    let label_w = label.size().x;
    painter.galley(pos2(x, mid - label.size().y / 2.0), label, color);
    x += label_w;
    if let Some(text) = &tab.badge {
        paint_badge(ui, text, pos2(x + GAP, mid), selected);
    }
}

/// Header-style badge pill: 16 px tall, radius 8, 6 px side padding.
fn paint_badge(ui: &egui::Ui, text: &str, left_mid: egui::Pos2, selected: bool) {
    let (fill, ink) = if selected {
        (
            theme::lerp(theme::chrome(), theme::accent(), 0.22),
            theme::accent_soft(),
        )
    } else {
        (theme::inset(ui), theme::muted(ui))
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.0), ink);
    let pill = Rect::from_min_size(
        pos2(left_mid.x, left_mid.y - 8.0),
        vec2(galley.size().x + 12.0, 16.0),
    );
    ui.painter().rect_filled(pill, 8.0, fill);
    ui.painter().text(
        pill.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.0),
        ink,
    );
}

/// The 2 px accent underline eases to the selected tab.
fn slide(ui: &egui::Ui, id: egui::Id, target: Rect, bottom: f32) {
    let ctx = ui.ctx();
    let left = ctx.animate_value_with_time(id.with("x"), target.left(), 0.16);
    let right = ctx.animate_value_with_time(id.with("r"), target.right(), 0.16);
    let bar = Rect::from_min_max(
        pos2(left + 4.0, bottom - 2.0),
        pos2((right - 4.0).max(left + 4.0), bottom),
    );
    ui.painter().rect_filled(bar, 1.0, theme::accent());
}
