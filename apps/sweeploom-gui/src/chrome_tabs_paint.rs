//! Painting for the header strip: one tab, its badge, the sliding bar, the overflow menu.

use std::time::Duration;

use eframe::egui::{
    self, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, WidgetInfo, WidgetType, pos2,
    vec2,
};

use super::fit::{GAP, ICON, PAD, SLIM};
use super::{RADIUS, TAB_H, paint};
use crate::icons;
use crate::theme;
use crate::top_tabs::{Badge, BadgeKind, Header, TabKey, TopTab};
use crate::widgets;
pub(super) fn draw_tab(
    ui: &mut egui::Ui,
    rect: Rect,
    tab: &TopTab,
    selected: bool,
    label: bool,
    pill: Option<(&Badge, f32)>,
) -> bool {
    let id = Id::new(("top-tab", tab.key));
    let response = widgets::pointer(ui.interact(rect, id, Sense::click()));
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, tab.long)
    });
    let ctx = ui.ctx().clone();
    let hover = ctx.animate_bool_with_time(id.with("hover"), response.hovered(), 0.10);
    let lit = ctx.animate_bool_with_time(id.with("sel"), selected, 0.14);
    let dark = ui.visuals().dark_mode;
    let (hover_fill, selected_fill, icon, ink) = paint::tab_paint(dark, selected);
    let fill = theme::lerp(
        theme::lerp(Color32::TRANSPARENT, hover_fill, hover),
        selected_fill,
        lit,
    );
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, fill);
    if lit > 0.04 {
        painter.rect_stroke(
            rect,
            RADIUS,
            paint::tab_outline(dark, lit),
            StrokeKind::Inside,
        );
    }
    let icon_x = if label {
        rect.left() + PAD
    } else {
        rect.center().x - ICON / 2.0
    };
    let icon_rect =
        Rect::from_min_size(pos2(icon_x, rect.center().y - ICON / 2.0), vec2(ICON, ICON));
    icons::paint(painter, tab.glyph, icon_rect, icon);
    if label {
        let galley = painter.layout_no_wrap(tab.label.to_owned(), FontId::proportional(13.0), ink);
        let at = pos2(
            icon_rect.right() + GAP,
            rect.center().y - galley.size().y / 2.0,
        );
        let end = at.x + galley.size().x;
        painter.galley(at, galley, ink);
        if let Some((badge, width)) = pill {
            draw_badge(ui, pos2(end + GAP, rect.center().y), badge, width, selected);
        }
    }
    response.clone().on_hover_text(&tab.tip);
    response.clicked() && !selected
}

fn draw_badge(ui: &egui::Ui, left_center: Pos2, badge: &Badge, width: f32, selected: bool) {
    let rect = Rect::from_min_size(pos2(left_center.x, left_center.y - 8.0), vec2(width, 16.0));
    let (mut fill, mut ink) = paint::badge_colors(ui, selected);
    if badge.kind == BadgeKind::Warn {
        (fill, ink) = (
            theme::tone_bg(ui, theme::Tone::Warn),
            theme::tone(ui, theme::Tone::Warn),
        );
    }
    ui.painter().rect_filled(rect, 8.0, fill);
    if badge.kind == BadgeKind::Busy {
        let t = ui.input(|input| input.time) as f32;
        let pulse = 0.55 + 0.45 * (t * 3.0).sin().abs();
        ui.painter()
            .circle_filled(rect.center(), 3.0, ink.gamma_multiply(pulse));
        ui.ctx().request_repaint_after(Duration::from_millis(80));
        return;
    }
    let galley = ui
        .painter()
        .layout_no_wrap(badge.text.clone(), FontId::proportional(11.0), ink);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, ink);
}

pub(super) fn slide_bar(ui: &egui::Ui, chosen: Option<Rect>, bottom: f32) {
    let Some(tab) = chosen else { return };
    let ctx = ui.ctx();
    let x = ctx.animate_value_with_time(Id::new("top-tab-bar-x"), tab.left() + 6.0, 0.16);
    let w = ctx.animate_value_with_time(
        Id::new("top-tab-bar-w"),
        (tab.width() - 12.0).max(8.0),
        0.16,
    );
    let bar = Rect::from_min_size(pos2(x, bottom - 2.0), vec2(w, 2.0));
    ui.painter().rect_filled(bar, 1.0, theme::accent());
}

pub(super) fn overflow(
    ui: &mut egui::Ui,
    at: Pos2,
    header: &Header,
    hidden: &[usize],
    picked: &mut Option<TabKey>,
) {
    let rect = Rect::from_min_size(at, vec2(SLIM, TAB_H));
    let response = widgets::pointer(ui.interact(rect, Id::new("top-tab-overflow"), Sense::click()));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "More tabs"));
    let (_, _, icon, _) = paint::tab_paint(ui.visuals().dark_mode, false);
    for dx in [-5.0, 0.0, 5.0] {
        ui.painter()
            .circle_filled(rect.center() + vec2(dx, 0.0), 1.4, icon);
    }
    egui::Popup::menu(&response).show(|ui| {
        for &i in hidden {
            let tab = &header.tabs[i];
            let text = match &tab.badge {
                Some(badge) if badge.kind != BadgeKind::Busy => {
                    format!("{}  {}", tab.label, badge.text)
                }
                _ => tab.label.to_owned(),
            };
            ui.horizontal(|ui| {
                icons::show(ui, tab.glyph, 14.0, theme::muted(ui));
                if ui
                    .selectable_label(false, text)
                    .on_hover_text(tab.long)
                    .clicked()
                {
                    *picked = Some(tab.key);
                    ui.close();
                }
            });
        }
    });
}

/// Screen glyph and name, for screens without tabs.
pub(crate) fn title(ui: &mut egui::Ui, header: &Header) {
    let ink = paint::title_color(ui.visuals().dark_mode);
    icons::show(ui, header.glyph, 16.0, ink);
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(header.title)
            .size(15.0)
            .strong()
            .color(ink),
    );
}

/// The `?` mark carrying the screen's static help.
pub(crate) fn help_mark(ui: &mut egui::Ui, help: &str) {
    if help.is_empty() {
        return;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
    let ink = theme::muted(ui);
    ui.painter()
        .circle_stroke(rect.center(), 8.5, Stroke::new(1.0_f32, ink));
    let galley = ui
        .painter()
        .layout_no_wrap("?".to_owned(), FontId::proportional(12.0), ink);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, ink);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, help));
    response.on_hover_ui(|ui| {
        ui.set_max_width(340.0);
        ui.label(help);
    });
}
