//! Underline tab bar with an optional glyph and badge per tab.
#![allow(dead_code)]

use eframe::egui::{self, FontId, Sense, vec2};

use super::pointer;
use crate::icons::{self, Glyph};
use crate::theme;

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
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::LG;
        for tab in tabs {
            let selected = *value == tab.key;
            let color = if selected {
                ui.visuals().text_color()
            } else {
                theme::muted(ui)
            };
            let label =
                ui.painter()
                    .layout_no_wrap(tab.label.clone(), FontId::proportional(14.0), color);
            let badge = tab.badge.as_ref().map(|text| {
                ui.painter().layout_no_wrap(
                    text.clone(),
                    FontId::proportional(11.5),
                    theme::muted(ui),
                )
            });
            let glyph_w = if tab.glyph.is_some() { 20.0 } else { 0.0 };
            let badge_w = badge.as_ref().map_or(0.0, |g| g.size().x + 6.0);
            let size = vec2(glyph_w + label.size().x + badge_w, label.size().y + 10.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let response = pointer(response);
            let mut x = rect.left();
            if let Some(glyph) = tab.glyph {
                let icon = egui::Rect::from_min_size(
                    egui::pos2(x, rect.center().y - 7.0),
                    vec2(14.0, 14.0),
                );
                icons::paint(ui.painter(), glyph, icon, color);
                x += glyph_w;
            }
            ui.painter()
                .galley(egui::pos2(x, rect.top() + 2.0), label.clone(), color);
            if let Some(badge) = badge {
                let at = egui::pos2(x + label.size().x + 6.0, rect.top() + 4.0);
                ui.painter().galley(at, badge, theme::muted(ui));
            }
            let line = egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 1.0),
                egui::pos2(rect.right(), rect.bottom() + 1.0),
            );
            if selected {
                ui.painter().rect_filled(line, 1.0, theme::accent());
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(line, 1.0, theme::card_stroke(ui).color);
            }
            if response.clicked() && !selected {
                *value = tab.key;
                changed = true;
            }
        }
    });
    changed
}
