//! The modal frame (spec 4.2): header with icon, title, live subtitle, big value and close; the tab
//! bar with glyphs and badges; the fixed body; the footer with a caption and link chips.

use eframe::egui::{self, Align, Frame, Layout, RichText, Sense, UiBuilder, vec2};

use super::bodies::{self, Head};
use super::{Tab, Vital};
use crate::app::SweepLoomApp;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;
use crate::widgets::modal::{FADE_S, FOOTER_H, HEADER_H, PAD, backdrop, size_for, surface};
use crate::widgets::{self, TAB_BAR_HEIGHT, TabSpec};

/// What the last drawn body measured: `(height, overflow)`. Tests read it.
pub(super) fn fit_id() -> egui::Id {
    egui::Id::new("sweeploom-vitals-fit")
}

/// Draw the open modal, if any. Esc and a click outside close it.
pub(super) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let Some((vital, tab)) = app.vitals.current() else {
        return;
    };
    let size = size_for(ctx.content_rect().size());
    let fade = ctx.animate_bool_with_time(egui::Id::new("sweeploom-vitals-fade"), true, FADE_S);
    let mut picked = None;
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("sweeploom-vitals"))
        .frame(Frame::NONE)
        .backdrop_color(backdrop(ctx, fade, false))
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            surface(ui).show(ui, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                close = header(ui, app, size.x, vital);
                if !vital.tabs().is_empty() {
                    picked = tab_bar(ui, app, size.x, vital, tab);
                }
                body(ui, app, size, vital, tab);
                footer(ui, app, size.x, vital, tab);
            });
        });
    if let Some(tab) = picked {
        app.vitals.set_tab(tab);
    }
    // With the Inspector on top, Esc and the backdrop belong to it: never let this modal's
    // should_close consume the key first.
    let inspector_on_top = app.inspect.is_open();
    if close || (!inspector_on_top && modal.should_close()) {
        // Focus goes back to the element that opened the modal.
        if let Some(id) = app.vitals.open.as_ref().and_then(|open| open.from) {
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
        app.vitals.close();
    }
}

fn header(ui: &mut egui::Ui, app: &SweepLoomApp, width: f32, vital: Vital) -> bool {
    let Head {
        glyph,
        subtitle,
        value,
        tone,
    } = bodies::head(app, vital);
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
    let inner = rect.shrink2(vec2(PAD, 12.0));
    let tile = egui::Rect::from_min_size(inner.left_top() + vec2(0.0, 2.0), vec2(36.0, 36.0));
    ui.painter()
        .rect_filled(tile, theme::RADIUS as f32, theme::tone_bg(ui, tone));
    icons::paint(ui.painter(), glyph, tile.shrink(8.0), theme::tone(ui, tone));
    let text = egui::Rect::from_min_max(
        inner.left_top() + vec2(48.0, 0.0),
        inner.right_bottom() - vec2(200.0, 0.0),
    );
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
    );
    left.set_clip_rect(text);
    left.label(RichText::new(vital.title()).size(17.0).strong());
    let subtitle = if let Some(at) = crate::rewind::shown_at(app) {
        format!(
            "Live · timeline paused at {} · {subtitle}",
            crate::rewind::hms(at)
        )
    } else {
        subtitle
    };
    left.add(
        egui::Label::new(RichText::new(subtitle).size(13.0).color(theme::muted(ui))).truncate(),
    );
    let right = egui::Rect::from_min_max(
        egui::pos2(inner.right() - 196.0, inner.top()),
        inner.right_bottom(),
    );
    let mut aside = ui.new_child(
        UiBuilder::new()
            .max_rect(right)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let closed = close_button(&mut aside).clicked();
    aside.add_space(theme::MD);
    let color = if tone == theme::Tone::Neutral {
        ui.visuals().strong_text_color()
    } else {
        theme::tone(ui, tone)
    };
    aside.label(RichText::new(value).size(22.0).strong().color(color));
    closed
}

/// A painted cross (the font has no close glyph), as the Inspector draws it.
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
    let cross = egui::Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
    icons::paint(ui.painter(), Glyph::Tab(TabGlyph::Close), cross, color);
    widgets::pointer(response).on_hover_text("Close (Esc)")
}

fn glyph(tab: Tab) -> Glyph {
    Glyph::Tab(match tab {
        Tab::Overview => TabGlyph::Info,
        Tab::Cores => TabGlyph::Grid,
        Tab::Details => TabGlyph::Rules,
        Tab::Composition => TabGlyph::Layers,
        Tab::Hardware => TabGlyph::Package,
        Tab::Adapters => TabGlyph::Antenna,
        Tab::Engines => TabGlyph::Model,
        Tab::Apps => TabGlyph::TabPair,
        Tab::Volumes => TabGlyph::Archive,
        Tab::Activity => TabGlyph::Pulse,
        Tab::Locations => TabGlyph::FolderOpen,
        Tab::Reclaim => TabGlyph::Trash,
        Tab::Npu => TabGlyph::Model,
    })
}

fn tab_bar(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    width: f32,
    vital: Vital,
    tab: Tab,
) -> Option<Tab> {
    let (bar, _) = ui.allocate_exact_size(vec2(width, TAB_BAR_HEIGHT), Sense::hover());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(bar.shrink2(vec2(PAD - 6.0, 0.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    let specs: Vec<_> = vital
        .tabs_on(app.vitals.npu_present())
        .iter()
        .map(|t| {
            let mut spec = TabSpec::new(*t, t.label());
            spec.glyph = Some(glyph(*t));
            spec.badge = bodies::badge(app, vital, *t);
            spec
        })
        .collect();
    let mut chosen = tab;
    widgets::tab_bar(&mut child, &mut chosen, &specs).then_some(chosen)
}

fn body(ui: &mut egui::Ui, app: &mut SweepLoomApp, size: egui::Vec2, vital: Vital, tab: Tab) {
    let bar = if vital.tabs().is_empty() {
        0.0
    } else {
        TAB_BAR_HEIGHT
    };
    let height = (size.y - HEADER_H - FOOTER_H - bar).max(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(size.x, height), Sense::hover());
    let inner = rect.shrink(PAD);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("vitals-body", vital, tab))
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(inner);
    child.spacing_mut().item_spacing = vec2(theme::SM, 0.0);
    bodies::draw(app, &mut child, vital, tab);
    let overflow = (child.min_rect().bottom() - inner.bottom()).max(0.0);
    ui.ctx()
        .data_mut(|d| d.insert_temp(fit_id(), (inner.height(), overflow)));
}

fn footer(ui: &mut egui::Ui, app: &mut SweepLoomApp, width: f32, vital: Vital, tab: Tab) {
    let (caption, links) = bodies::footer(app, vital, tab);
    let (rect, _) = ui.allocate_exact_size(vec2(width, FOOTER_H), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.top(), theme::card_stroke(ui));
    let inner = rect.shrink2(vec2(PAD, 10.0));
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.add(egui::Label::new(RichText::new(caption).size(12.5).color(theme::muted(ui))).truncate());
    let mut go = None;
    row.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        for (label, dest) in links.into_iter().rev() {
            if widgets::link_chip(ui, &label).clicked() {
                go = Some(dest);
            }
        }
    });
    if let Some(dest) = go {
        app.go(dest);
    }
}
