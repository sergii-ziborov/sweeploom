//! Pieces shared by the three tabs: stat tiles, path rows, banners, state cards.

use std::path::Path;

use eframe::egui::{self, Align, Layout, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use super::Action;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

/// One stat tile of the Overview and Disk tabs.
pub(super) struct Tile {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
    pub tone: Tone,
    pub meter: Option<f32>,
    /// A short word in a small face instead of a big number.
    pub word: bool,
    /// Draws a chevron and reports clicks.
    pub nav: bool,
}

impl Tile {
    /// A number tile.
    pub(super) fn new(label: &'static str, value: String, sub: String) -> Self {
        Self {
            label,
            value,
            sub,
            tone: Tone::Neutral,
            meter: None,
            word: false,
            nav: false,
        }
    }

    /// A tile that says one muted word, such as "Not readable".
    pub(super) fn word(label: &'static str, value: &str, sub: &str) -> Self {
        Self {
            word: true,
            tone: Tone::Muted,
            ..Self::new(label, value.to_owned(), sub.to_owned())
        }
    }
}

/// The tiles in one row of fixed `height`, four across. The tier decides how
/// much each shows: label, value, supporting line and meter; or, at the
/// smallest tier, label and value on one line over the meter.
pub(super) fn tile_row(
    ui: &mut egui::Ui,
    items: &[Tile],
    height: f32,
    tier: widgets::fit::Tier,
) -> Option<usize> {
    let gap = theme::MD;
    let width =
        (ui.available_width() - gap * (items.len().max(1) - 1) as f32) / items.len().max(1) as f32;
    let mut clicked = None;
    widgets::row(ui, height, |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, tile) in items.iter().enumerate() {
            let size = vec2(width.floor(), height);
            if draw_tile(ui, tile, size, tier).clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// One line banner of exactly `height`, the text cut to fit.
pub(super) fn banner_line(ui: &mut egui::Ui, tone: Tone, text: &str, height: f32) {
    let color = theme::tone(ui, tone);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect(
        rect,
        8.0,
        theme::tone_bg(ui, tone),
        Stroke::new(1.0_f32, color.gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(12.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.set_clip_rect(rect.intersect(ui.clip_rect()));
    row.spacing_mut().item_spacing.x = theme::SM;
    icons::show(&mut row, Glyph::Tab(TabGlyph::Info), 14.0, color);
    row.add(egui::Label::new(RichText::new(text).color(color)).truncate())
        .on_hover_text(text);
}

fn draw_tile(
    ui: &mut egui::Ui,
    tile: &Tile,
    size: egui::Vec2,
    tier: widgets::fit::Tier,
) -> egui::Response {
    let response = widgets::card_box(ui, size, tile.nav, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if tier == widgets::fit::Tier::Tight {
            return tight_tile(ui, tile);
        }
        ui.add(
            egui::Label::new(RichText::new(tile.label).size(12.5).color(theme::muted(ui)))
                .selectable(false)
                .truncate(),
        );
        let (text, color) = (tile.value.as_str(), theme::tone(ui, tile.tone));
        let value = RichText::new(text).color(color);
        let value = if tile.word {
            value.size(15.0)
        } else {
            value.size(24.0).strong()
        };
        ui.add(egui::Label::new(value).selectable(false).truncate());
        if !tile.sub.is_empty() && tier == widgets::fit::Tier::Roomy {
            ui.add(
                egui::Label::new(RichText::new(&tile.sub).size(12.5).color(theme::muted(ui)))
                    .selectable(false)
                    .truncate(),
            );
        }
        if let Some(fill) = tile.meter {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                let accent = theme::series(ui, 0);
                widgets::meter(ui, fill, accent, ui.available_width().max(24.0), 6.0);
            });
        }
    });
    let response = if tile.sub.is_empty() || tier == widgets::fit::Tier::Roomy {
        response
    } else {
        response.on_hover_text(&tile.sub)
    };
    if tile.nav {
        let response = widgets::pointer(response);
        paint_chevron(ui, response.rect, response.hovered());
        return response;
    }
    response
}

/// Label and value on one line, the meter under it; the sub line is a tooltip.
fn tight_tile(ui: &mut egui::Ui, tile: &Tile) {
    // Room for the chevron of a tile that opens another tab.
    if tile.nav {
        ui.set_max_width(ui.available_width() - 18.0);
    }
    widgets::row(ui, 24.0, |ui| {
        ui.add(
            egui::Label::new(RichText::new(tile.label).size(12.5).color(theme::muted(ui)))
                .selectable(false)
                .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let value = RichText::new(&tile.value).color(theme::tone(ui, tile.tone));
            let value = if tile.word {
                value.size(14.0)
            } else {
                value.size(19.0).strong()
            };
            ui.add(egui::Label::new(value).selectable(false).truncate());
        });
    });
    ui.add_space(4.0);
    if let Some(fill) = tile.meter {
        let accent = theme::series(ui, 0);
        widgets::meter(ui, fill, accent, ui.available_width().max(24.0), 6.0);
    }
}

fn paint_chevron(ui: &egui::Ui, rect: egui::Rect, hovered: bool) {
    if hovered {
        ui.painter().rect_stroke(
            rect,
            f32::from(theme::RADIUS_LG),
            Stroke::new(1.0_f32, theme::accent()),
            StrokeKind::Inside,
        );
    }
    let color = if hovered {
        theme::accent()
    } else {
        theme::muted(ui)
    };
    let c = pos2(rect.right() - 20.0, rect.top() + 22.0);
    let stroke = Stroke::new(1.6_f32, color);
    ui.painter()
        .line_segment([c + vec2(-2.5, -4.5), c + vec2(2.0, 0.0)], stroke);
    ui.painter()
        .line_segment([c + vec2(2.0, 0.0), c + vec2(-2.5, 4.5)], stroke);
}

/// Color of a link: the soft accent on dark, a deeper amber where that would wash out.
pub(super) fn link_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        theme::accent_soft()
    } else {
        egui::Color32::from_rgb(133, 86, 15)
    }
}

/// The file manager's name on this OS.
pub(super) fn reveal_label() -> &'static str {
    if cfg!(windows) {
        "Show in Explorer"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show in folder"
    }
}

/// A labelled path with Copy and Show buttons. "Not readable" when unknown.
pub(super) fn path_row(
    ui: &mut egui::Ui,
    label: &str,
    path: Option<&Path>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        let (rect, _) = ui.allocate_exact_size(vec2(124.0, 20.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            theme::muted(ui),
        );
        let Some(path) = path else {
            ui.label(RichText::new("Not readable").color(theme::muted(ui)));
            return;
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, reveal_label(), true).clicked() {
                actions.push(Action::OpenPath(path.to_path_buf()));
            }
            if widgets::button(ui, "Copy", true).clicked() {
                actions.push(Action::Copy(path.display().to_string()));
            }
            let text = crate::format::short_path(path);
            let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(text).truncate().selectable(true));
            });
        });
    });
}

/// Tinted one-line banner.
pub(super) fn banner(ui: &mut egui::Ui, tone: Tone, text: &str) {
    let color = theme::tone(ui, tone);
    egui::Frame::new()
        .fill(theme::tone_bg(ui, tone))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::SM;
                icons::show(ui, Glyph::Tab(TabGlyph::Info), 14.0, color);
                ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
            });
        });
}

/// A card with an icon and one sentence, for states that replace content.
pub(super) fn state_card(ui: &mut egui::Ui, glyph: Option<Glyph>, text: &str, busy: bool) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::MD;
            if busy {
                ui.spinner();
            } else if let Some(glyph) = glyph {
                icons::show(ui, glyph, 20.0, theme::muted(ui));
            }
            ui.add(egui::Label::new(RichText::new(text).size(13.5)).wrap());
        });
    });
}
