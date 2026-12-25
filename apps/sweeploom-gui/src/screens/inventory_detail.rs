//! Inspector-style shell for read-only Startup and Service details.

use eframe::egui::{self, Align, Frame, Layout, Rect, RichText, Sense, UiBuilder, vec2};

use super::inventory_view::DetailTab;
use crate::icons::{Glyph, TabGlyph};
use crate::theme;
use crate::widgets::{self, TAB_BAR_HEIGHT, TabSpec};

const HEADER_HEIGHT: f32 = 64.0;
const FOOTER_HEIGHT: f32 = 56.0;
const PAD: f32 = 20.0;

pub(super) struct DetailModel {
    pub(super) glyph: Glyph,
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) status: Option<String>,
    pub(super) chips: Vec<(String, theme::Tone)>,
    pub(super) executable: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DetailSection {
    Body,
    Footer,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    id: &str,
    open: &mut bool,
    model: &DetailModel,
    tab: &mut DetailTab,
    mut content: impl FnMut(&mut egui::Ui, DetailTab, DetailSection),
) {
    let ctx = ui.ctx().clone();
    let size = modal_size(ctx.content_rect().size());
    let modal = egui::Modal::new(egui::Id::new(id))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(&ctx, 1.0))
        .show(&ctx, |ui| {
            crate::inspect::surface(ui).show(ui, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let (header, _) =
                    ui.allocate_exact_size(vec2(size.x, HEADER_HEIGHT), Sense::hover());
                draw_header(ui, header, model, open);
                crate::inspect::hairline(ui, header);
                let (tabs, _) =
                    ui.allocate_exact_size(vec2(size.x, TAB_BAR_HEIGHT), Sense::hover());
                draw_tabs(ui, tabs, tab);

                let body_height =
                    (size.y - HEADER_HEIGHT - TAB_BAR_HEIGHT - FOOTER_HEIGHT).max(120.0);
                let (body, _) = ui.allocate_exact_size(vec2(size.x, body_height), Sense::hover());
                let mut body_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::top_down(Align::Min)),
                );
                egui::ScrollArea::vertical()
                    .id_salt(format!("{id}-scroll"))
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .max_height(body.height())
                    .show(&mut body_ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(PAD);
                            ui.vertical(|ui| {
                                ui.set_max_width((body.width() - 2.0 * PAD - 12.0).max(160.0));
                                ui.add_space(PAD);
                                content(ui, *tab, DetailSection::Body);
                                ui.add_space(PAD);
                            });
                        });
                    });

                let (footer, _) =
                    ui.allocate_exact_size(vec2(size.x, FOOTER_HEIGHT), Sense::hover());
                crate::inspect::hairline(
                    ui,
                    Rect::from_min_size(footer.min, vec2(footer.width(), 1.0)),
                );
                let mut footer_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(footer.shrink2(vec2(PAD, 0.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                footer_ui.spacing_mut().item_spacing.x = theme::SM;
                content(&mut footer_ui, *tab, DetailSection::Footer);
            });
        });
    if modal.should_close() {
        *open = false;
    }
}

fn modal_size(screen: egui::Vec2) -> egui::Vec2 {
    let available = (screen - vec2(32.0, 32.0)).max(vec2(280.0, 240.0));
    vec2(
        (screen.x * 0.86).clamp(360.0, 1280.0).min(available.x),
        (screen.y * 0.86).clamp(320.0, 920.0).min(available.y),
    )
}

fn draw_header(ui: &mut egui::Ui, rect: Rect, model: &DetailModel, open: &mut bool) {
    let inner = rect.shrink2(vec2(PAD, 0.0));
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if crate::inspect::close_button(&mut right).clicked() {
        *open = false;
    }
    let right_edge = (right.min_rect().left() - theme::MD).max(inner.left() + 120.0);
    let left_rect = Rect::from_min_max(inner.min, egui::pos2(right_edge, inner.bottom()));
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left.set_clip_rect(left_rect);
    crate::icons::show(&mut left, model.glyph, 32.0, theme::accent());
    left.add_space(theme::SM);
    left.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            let room = (left_rect.width() - 32.0 - 24.0 - 250.0).max(80.0);
            let title = ui
                .scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(
                        egui::Label::new(RichText::new(&model.title).size(18.0).strong())
                            .truncate()
                            .selectable(false),
                    )
                })
                .response;
            if let Some(path) = &model.executable {
                title.on_hover_text(crate::format::short_path(path));
            }
            if let Some(status) = &model.status {
                widgets::status_pill(ui, status);
            }
            for (text, tone) in &model.chips {
                widgets::pill(ui, text, *tone);
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(&model.subtitle)
                    .size(12.5)
                    .color(theme::muted(ui)),
            )
            .truncate()
            .selectable(false),
        );
    });
}

fn draw_tabs(ui: &mut egui::Ui, rect: Rect, tab: &mut DetailTab) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    let mut overview = TabSpec::new(DetailTab::Overview, "Overview");
    overview.glyph = Some(Glyph::Tab(TabGlyph::Info));
    let mut resources = TabSpec::new(DetailTab::Resources, "Resources");
    resources.glyph = Some(Glyph::Cpu);
    widgets::tab_bar(&mut child, tab, &[overview, resources]);
}
