//! The Items tab when unlocked: the layout of toolbar, rail, list and detail, the list itself and the keys.

use eframe::egui::{self, Key, Modifiers, Sense, vec2};
use sweeploom_vault::ItemSummary;

use super::parts;
use super::toolbar::{column, rail, toolbar};
use super::view::{ROW_H, needs_attention, scroll_target, visible};
use crate::app::SweepLoomApp;
use crate::icons::{self, Glyph, TabGlyph, VaultGlyph};
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::fit;

/// Id of the search box, for focus and keys.
pub(super) fn search_id() -> egui::Id {
    egui::Id::new("vault.search")
}

/// Whether the search box had focus in the last frame. egui drops focus on Esc before any code runs,
/// so this is how the keys still know the Esc was meant for the search box.
fn had_focus_id() -> egui::Id {
    egui::Id::new("vault.search.had_focus")
}

/// Called by the toolbar after it drew the search box.
pub(super) fn remember_search_focus(ctx: &egui::Context, focused: bool) {
    ctx.data_mut(|data| data.insert_temp(had_focus_id(), focused));
}

/// The unlocked Items tab.
pub(super) fn unlocked(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let shown = visible(
        &app.vault.data.summaries,
        &app.vault.view,
        &app.vault.data.usage,
    );
    app.vault.view.matches = shown.len();
    keys(app, ui.ctx(), &shown);
    toolbar(app, ui);
    ui.add_space(theme::SM);
    super::empty::banner(app, ui);
    let wide = ui.available_width() >= 980.0;
    fit::trailing(ui, 0.0, |ui, _| {
        let height = ui.available_height();
        let width = ui.available_width();
        if app.vault.data.ready && app.vault.data.summaries.is_empty() {
            super::empty::empty_vault(app, ui);
            return;
        }
        let (rail_w, list_w) = if wide { (168.0, 280.0) } else { (0.0, 236.0) };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if wide {
                column(ui, vec2(rail_w, height), |ui| rail(app, ui));
            }
            column(ui, vec2(list_w, height), |ui| list(app, ui, &shown));
            let rest = (width - rail_w - list_w).max(200.0);
            column(ui, vec2(rest, height), |ui| super::detail::pane(app, ui));
        });
    });
}

/// The scrolling list. Records its height for the layout tests.
fn list(app: &mut SweepLoomApp, ui: &mut egui::Ui, shown: &[usize]) {
    let height = ui.available_height();
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new("vault.list"), height));
    ui.set_width(ui.available_width());
    if !app.vault.data.ready {
        super::empty::skeleton(ui, height);
        return;
    }
    if shown.is_empty() {
        super::empty::no_rows(app, ui);
        return;
    }
    let mut scroll = super::scroll::list("vault.list.scroll", height);
    if let Some(index) = app.vault.view.scroll_to.take() {
        scroll = scroll.vertical_scroll_offset(scroll_target(index, app.vault.view.scroll, height));
    }
    let mut clicked = None;
    let out = scroll.show_rows(ui, ROW_H, shown.len(), |ui, range| {
        for position in range {
            let item = &app.vault.data.summaries[shown[position]];
            let on = app.vault.data.selected.as_deref() == Some(item.name.as_str());
            if row(ui, item, on).clicked() {
                clicked = Some(item.name.clone());
            }
        }
    });
    app.vault.view.scroll = out.state.offset.y;
    if let Some(name) = clicked {
        app.vault.click_item(ui.ctx(), name);
    }
}

fn row(ui: &mut egui::Ui, item: &ItemSummary, on: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if on {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 1.0)),
            theme::RADIUS,
            theme::accent_soft().gamma_multiply(0.22),
        );
    } else if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 1.0)),
            theme::RADIUS,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let tile = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(32.0, 32.0));
    parts::monogram(ui, tile, &item.title, item.category);
    let text_x = tile.right() + 10.0;
    let clip = egui::Rect::from_min_max(
        egui::pos2(text_x, rect.top()),
        egui::pos2(rect.right() - 54.0, rect.bottom()),
    );
    let painter = ui.painter().with_clip_rect(clip);
    painter.text(
        egui::pos2(text_x, rect.top() + 9.0),
        egui::Align2::LEFT_TOP,
        &item.title,
        egui::FontId::proportional(14.0),
        ui.visuals().strong_text_color(),
    );
    painter.text(
        egui::pos2(text_x, rect.top() + 28.0),
        egui::Align2::LEFT_TOP,
        &item.subtitle,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    markers(ui, item, rect);
    widgets::pointer(response)
}

fn markers(ui: &egui::Ui, item: &ItemSummary, rect: egui::Rect) {
    let mut right = rect.right() - 8.0;
    let mut mark = |glyph: Glyph, color: egui::Color32| {
        let at = egui::Rect::from_center_size(
            egui::pos2(right - 7.0, rect.center().y),
            vec2(14.0, 14.0),
        );
        icons::paint(ui.painter(), glyph, at, color);
        right -= 18.0;
    };
    if item.favorite {
        mark(
            Glyph::Vault(VaultGlyph::Star),
            theme::tone(ui, Tone::Caution),
        );
    }
    if needs_attention(item) {
        mark(Glyph::Tab(TabGlyph::Alert), theme::tone(ui, Tone::Caution));
    }
    if item.has_totp {
        mark(Glyph::Vault(VaultGlyph::Clock), theme::muted(ui));
    }
}

/// Up, Down, Enter and the shortcut table (A.8). Typing in a field other than the search box
/// leaves the keys alone.
fn keys(app: &mut SweepLoomApp, ctx: &egui::Context, shown: &[usize]) {
    let had = ctx.data(|data| data.get_temp::<bool>(had_focus_id())) == Some(true);
    let in_search =
        ctx.memory(|mem| mem.has_focus(search_id()) || (had && mem.focused().is_none()));
    if !in_search && ctx.wants_keyboard_input() {
        return;
    }
    if app.vault.edit.is_some() && !in_search {
        return;
    }
    let (down, up, enter, esc) = ctx.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::ArrowDown),
            input.consume_key(Modifiers::NONE, Key::ArrowUp),
            input.consume_key(Modifiers::NONE, Key::Enter),
            input.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let at = app.vault.data.selected.as_deref().and_then(|name| {
        shown
            .iter()
            .position(|&index| app.vault.data.summaries[index].name == name)
    });
    let target = match (down, up, at) {
        (true, _, None) | (_, true, None) => Some(0),
        (true, _, Some(i)) => Some((i + 1).min(shown.len().saturating_sub(1))),
        (_, true, Some(i)) => Some(i.saturating_sub(1)),
        _ => None,
    };
    if let Some(position) = target.filter(|_| !shown.is_empty()) {
        let name = app.vault.data.summaries[shown[position]].name.clone();
        app.vault.click_item(ctx, name);
        app.vault.view.scroll_to = Some(position);
    }
    if esc {
        if app.vault.view.query.is_empty() {
            ctx.memory_mut(|mem| mem.surrender_focus(search_id()));
        } else {
            app.vault.view.query.clear();
            // The first Esc only empties the box; a second one lets go (A.8).
            ctx.memory_mut(|mem| mem.request_focus(search_id()));
        }
    }
    if enter && app.vault.data.selected.is_some() {
        app.vault.start_edit(ctx);
    }
    if !in_search {
        super::header::shortcuts(app, ctx);
    }
    if ctx.input(|input| input.key_pressed(Key::F) && input.modifiers.command) {
        ctx.memory_mut(|mem| mem.request_focus(search_id()));
    }
}
