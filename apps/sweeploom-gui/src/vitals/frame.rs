//! The modal frame: header, tab bar, body and footer. Package O fills the body of each tab.
//!
//! **Stub.** The frame is final: surface, size and veil come from `widgets::modal`.

use eframe::egui::{self, Align, Frame, Layout, Sense, UiBuilder, vec2};

use super::{Tab, Vital};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::widgets::modal::{FADE_S, FOOTER_H, HEADER_H, backdrop, size_for, surface};
use crate::widgets::{self, TAB_BAR_HEIGHT, TabSpec};

/// Draw the open modal, if any. Esc and a click outside close it.
pub(super) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let Some((vital, tab)) = app.vitals.current() else {
        return;
    };
    let size = size_for(ctx.content_rect().size());
    let fade = ctx.animate_bool_with_time(egui::Id::new("sweeploom-vitals-fade"), true, FADE_S);
    let mut picked = None;
    let modal = egui::Modal::new(egui::Id::new("sweeploom-vitals"))
        .frame(Frame::NONE)
        .backdrop_color(backdrop(ctx, fade, false))
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            surface(ui).show(ui, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                picked = content(ui, size, vital, tab);
            });
        });
    if let Some(tab) = picked {
        app.vitals.set_tab(tab);
    }
    if modal.should_close() {
        app.vitals.close();
    }
}

fn content(ui: &mut egui::Ui, size: egui::Vec2, vital: Vital, tab: Tab) -> Option<Tab> {
    let (head, _) = ui.allocate_exact_size(vec2(size.x, HEADER_H), Sense::hover());
    let mut title = ui.new_child(
        UiBuilder::new()
            .max_rect(head.shrink2(vec2(20.0, 12.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    title.heading(vital.title());
    let mut picked = None;
    if !vital.tabs().is_empty() {
        let (bar, _) = ui.allocate_exact_size(vec2(size.x, TAB_BAR_HEIGHT), Sense::hover());
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bar)
                .layout(Layout::top_down(Align::Min)),
        );
        let specs: Vec<_> = vital
            .tabs()
            .iter()
            .map(|tab| {
                let mut spec = TabSpec::new(*tab, tab.label());
                spec.glyph = Some(Glyph::Tab(TabGlyph::Info));
                spec
            })
            .collect();
        let mut chosen = tab;
        if widgets::tab_bar(&mut child, &mut chosen, &specs) {
            picked = Some(chosen);
        }
    }
    let body = size.y
        - HEADER_H
        - FOOTER_H
        - if vital.tabs().is_empty() {
            0.0
        } else {
            TAB_BAR_HEIGHT
        };
    let (rect, _) = ui.allocate_exact_size(vec2(size.x, body.max(0.0)), Sense::hover());
    let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink(20.0)));
    widgets::caption(
        &mut inner,
        format!(
            "{} · {} lands with the Overview modals package.",
            vital.title(),
            tab.label()
        ),
    );
    let (foot, _) = ui.allocate_exact_size(vec2(size.x, FOOTER_H), Sense::hover());
    let mut note = ui.new_child(UiBuilder::new().max_rect(foot.shrink2(vec2(20.0, 12.0))));
    widgets::caption(&mut note, "Sampled every second while open");
    picked
}
