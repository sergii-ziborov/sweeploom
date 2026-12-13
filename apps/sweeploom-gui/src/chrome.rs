//! Header and sidebar chrome.

use eframe::egui::{self, Color32, Margin, RichText};

use crate::app::SweepLoomApp;
use crate::icons;
use crate::nav::Nav;
use crate::screens;
use crate::theme;
use crate::widgets;

#[cfg(debug_assertions)]
#[path = "shots.rs"]
pub(crate) mod shots;

#[path = "chrome_paint.rs"]
mod paint;

#[cfg(test)]
#[path = "layout_fixtures.rs"]
pub(crate) mod layout_fixtures;
#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;

#[path = "chrome_header.rs"]
mod header;
#[path = "chrome_status.rs"]
mod status;
#[path = "chrome_status_paused.rs"]
mod status_paused;
#[path = "chrome_tabs.rs"]
mod tabs;
#[path = "chrome_window.rs"]
pub(crate) mod window;
pub(crate) use tabs::badges_hidden;
#[cfg(debug_assertions)]
pub(crate) use tabs::{overflow_popup_id, overflowing};

pub fn draw(ctx: &egui::Context, app: &mut SweepLoomApp) {
    #[cfg(debug_assertions)]
    shots::drive(ctx, app);
    // The core history follows live samples, never the shown moment (D7).
    if let Some(snapshot) = crate::rewind::live(app).snapshot {
        widgets::cpu_cores::record(ctx, snapshot);
    }
    restore_if_tiny(ctx);
    window::edge_resize(ctx);
    let dark = ctx.style().visuals.dark_mode;
    let hairline = paint::rail_stroke(dark);
    tabs::shortcuts(ctx, app);
    crate::rewind::keys(ctx, app);
    let header = crate::top_tabs::declare(app);
    let mut picked = None;
    let mut pill_clicked = false;
    egui::TopBottomPanel::top("header")
        .exact_height(52.0)
        .frame(
            egui::Frame::new()
                .fill(theme::chrome())
                .inner_margin(Margin {
                    left: 16,
                    right: if window::CUSTOM_FRAME { 8 } else { 16 },
                    top: 8,
                    bottom: 8,
                })
                .stroke(hairline),
        )
        .show(ctx, |ui| {
            // The whole header, margins included, is the title bar.
            let panel = ui.max_rect().expand2(egui::vec2(16.0, 8.0));
            window::title_bar_area(ui, panel);
            ui.style_mut().interaction.selectable_labels = false;
            (picked, pill_clicked) = ui
                .horizontal_centered(|ui| header::row(ui, app, &header))
                .inner;
        });
    if let Some(key) = picked {
        crate::top_tabs::pick(app, key);
    }
    if pill_clicked {
        crate::rewind::resume(app);
    }
    egui::SidePanel::left("nav")
        .resizable(false)
        .exact_width(212.0)
        .frame(
            egui::Frame::new()
                .fill(theme::chrome())
                .inner_margin(Margin::symmetric(12, 8))
                .stroke(hairline),
        )
        .show(ctx, |ui| {
            draw_nav(ui, app);
        });
    // The bar takes the page's 20-px top margin and 8 px of its bottom margin,
    // so the page height never changes (4.2 of the rewind spec).
    let bar = crate::rewind::bar_visible(app);
    let (top, bottom) = if bar { (0, 8) } else { (20, theme::LG as i8) };
    egui::CentralPanel::default()
        .frame(
            egui::Frame::central_panel(&ctx.style()).inner_margin(Margin {
                left: theme::XL as i8,
                right: theme::XL as i8,
                top,
                bottom,
            }),
        )
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            if bar {
                draw_bar(ui, app);
            }
            widgets::fit::page(ui, |ui| page(app, ui));
        });
    crate::vitals::show(ctx, app);
    crate::inspect::show(ctx, app);
    crate::netview::show_node(ctx, app);
    crate::watch::toast(ctx, app);
    crate::disks::show_dialog(ctx, app);
}

/// The timeline bar, painted into its own rect so the parent's item spacing
/// does not push the page down; `add_space` adds none.
fn draw_bar(ui: &mut egui::Ui, app: &mut SweepLoomApp) {
    let size = egui::vec2(ui.available_width(), crate::rewind::BAR_H);
    let rect = egui::Rect::from_min_size(ui.cursor().min, size);
    crate::rewind::bar(
        &mut ui.new_child(egui::UiBuilder::new().max_rect(rect)),
        app,
    );
    ui.add_space(crate::rewind::BAR_H + crate::rewind::BAR_GAP);
}

/// Timeline screens draw the shown moment. Every other screen draws inside
/// `with_live`, so it always shows now.
fn page(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    page_with(app, ui, draw_page);
}

/// `page` with the drawing passed in, so a test can see which state it gets.
pub(crate) fn page_with(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    draw: impl FnOnce(&mut SweepLoomApp, &mut egui::Ui),
) {
    if crate::rewind::timeline_screen(app) {
        draw(app, ui);
    } else {
        app.with_live(|app| draw(app, ui));
    }
}

fn draw_nav(ui: &mut egui::Ui, app: &mut SweepLoomApp) {
    // At the minimum window height every item must still fit (Vault and Settings
    // are the last items and used to fall off the bottom): tighter rows and gaps.
    let compact = ui.available_height() < 560.0;
    ui.spacing_mut().item_spacing.y = if compact { 1.0 } else { 2.0 };
    let mut last_section = "";
    for nav in Nav::ALL.into_iter().filter(|nav| nav.visible()) {
        if nav.section() != last_section {
            let first = last_section.is_empty();
            last_section = nav.section();
            let gap = match (first, compact) {
                (true, _) => 4.0,
                (false, true) => 6.0,
                (false, false) => 14.0,
            };
            ui.add_space(gap);
            paint::section_label(ui, last_section);
            ui.add_space(if compact { 1.0 } else { 4.0 });
        }
        nav_button(ui, app, nav, if compact { 3 } else { 7 });
    }
}

fn nav_button(ui: &mut egui::Ui, app: &mut SweepLoomApp, nav: Nav, pad: i8) {
    let selected = app.nav == nav;
    let id = ui.id().with(("nav-item", nav.label()));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(nav.label()), selected, 0.14);
    let h = ui
        .ctx()
        .animate_bool_with_time(id.with("hover"), hovered, 0.1);
    let (hover_fill, selected_fill, icon, label) =
        paint::nav_paint(ui.visuals().dark_mode, selected);
    let fill = theme::lerp(
        theme::lerp(Color32::TRANSPARENT, hover_fill, h),
        selected_fill,
        t,
    );
    let inner = egui::Frame::new()
        .fill(fill)
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, pad))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                icons::show(ui, nav.glyph(), 15.0, icon);
                let mut text = RichText::new(nav.label()).size(13.5).color(label);
                if selected {
                    text = text.strong();
                }
                ui.add(egui::Label::new(text).selectable(false));
            });
        });
    let response = widgets::pointer(ui.interact(inner.response.rect, id, egui::Sense::click()));
    paint::nav_mark(ui, response.rect, t);
    if let Some(badge) = crate::watch::sidebar_badge(app).filter(|_| nav == Nav::Watch) {
        let tone = widgets::Tone::Warn;
        let font = egui::FontId::proportional(11.0);
        let galley = ui
            .painter()
            .layout_no_wrap(badge.text, font, theme::tone(ui, tone));
        let size = egui::vec2((galley.size().x + 10.0).max(16.0), 16.0);
        let center = egui::pos2(
            response.rect.right() - 10.0 - size.x / 2.0,
            response.rect.center().y,
        );
        let pill = egui::Rect::from_center_size(center, size);
        ui.painter()
            .rect_filled(pill, 8.0, theme::tone_bg(ui, tone));
        ui.painter().galley(
            pill.center() - galley.size() / 2.0,
            galley,
            Color32::PLACEHOLDER,
        );
    }
    if response.clicked() {
        app.nav = nav;
    }
}

fn draw_page(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    match app.nav {
        Nav::Overview => screens::ui_overview(app, ui),
        Nav::Sessions => screens::ui_sessions(app, ui),
        Nav::History => screens::ui_history(app, ui),
        Nav::Cleanup | Nav::Projects => crate::native_cleanup::ui(app, ui),
        Nav::Disks => crate::disks::ui(app, ui),
        Nav::Browser => screens::ui_browser(app, ui),
        Nav::Network => screens::ui_network(app, ui),
        Nav::Watch => crate::watch::ui(app, ui),
        Nav::Ai => screens::ui_ai(app, ui),
        Nav::Vault => screens::ui_vault(app, ui),
        Nav::Settings => screens::ui_settings(app, ui),
    }
}

const MIN_W: f32 = 880.0;
const MIN_H: f32 = 600.0;

fn restore_if_tiny(ctx: &egui::Context) {
    let size = ctx.input(|input| input.viewport_rect().size());
    if !too_small(size.x, size.y) {
        return;
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1360.0, 860.0)));
}

fn too_small(width: f32, height: f32) -> bool {
    width < MIN_W || height < MIN_H
}

#[cfg(test)]
mod tests {
    #[test]
    fn persisted_icon_size_must_reset() {
        assert!(super::too_small(64.0, 64.0));
        assert!(!super::too_small(880.0, 600.0));
        assert!(!super::too_small(1360.0, 860.0));
    }
}
