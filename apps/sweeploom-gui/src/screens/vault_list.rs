//! The unlocked Vault: a status row and one card that takes the rest of the
//! page. The card switches between tokens, logins and pins; the list scrolls
//! inside it and the add form stays pinned under it.

use eframe::egui::{self, RichText};
use egui_extras::Column;

use super::super::vault_logins;
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::fit::{self, TABLE_HEAD};
use crate::widgets::{self, TABLE_ROW};

const SWITCH: &str = "vault-list";
const SEARCH: &str = "vault-search";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Part {
    #[default]
    Tokens,
    Logins,
    Pins,
}

impl Part {
    /// The switch is kept as an index so tests can set it.
    fn at(index: usize) -> Self {
        [Self::Tokens, Self::Logins, Self::Pins]
            .get(index)
            .copied()
            .unwrap_or_default()
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Height of the pinned add form per part, including its top rule.
fn form_height(part: Part) -> f32 {
    match part {
        Part::Tokens => 52.0,
        Part::Logins => 112.0,
        Part::Pins => 108.0,
    }
}

pub(super) fn unlocked(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    status_row(app, ui);
    messages(app, ui);
    ui.add_space(theme::SM);
    fit::trailing(ui, 0.0, |ui, body| {
        let size = egui::vec2(ui.available_width(), body + TABLE_HEAD);
        let id = ui.id().with(SWITCH);
        fit::card_fixed(ui, id, size, |ui| card(app, ui));
    });
}

/// Folder, state and the actions that apply to the whole vault.
fn status_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let busy = app.vault.busy();
    widgets::row(ui, 28.0, |ui| {
        let folder = std::path::Path::new(&app.vault.folder)
            .file_name()
            .map_or_else(
                || app.vault.folder.clone(),
                |n| n.to_string_lossy().into_owned(),
            );
        widgets::chip(ui, &folder, theme::inset(ui), theme::muted(ui))
            .on_hover_text(&app.vault.folder);
        widgets::pill(ui, "Unlocked", theme::Tone::Ok);
        if busy {
            ui.spinner();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::button(ui, "Lock", !busy).clicked() {
                app.vault.lock();
            }
            if !crate::edition::STORE && widgets::button(ui, "Bind passkey", !busy).clicked() {
                app.vault.bind_passkey();
            }
        });
    });
}

/// The last error and note, one line each.
fn messages(app: &SweepLoomApp, ui: &mut egui::Ui) {
    if let Some(error) = &app.vault.error {
        let text = RichText::new(error).color(ui.visuals().error_fg_color);
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(error);
    }
    if !app.vault.note.is_empty() {
        let text = RichText::new(&app.vault.note)
            .size(12.5)
            .color(theme::muted(ui));
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(&app.vault.note);
    }
}

fn card(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let key = egui::Id::new(SWITCH);
    let mut part = Part::at(ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0));
    let search_id = egui::Id::new(SEARCH);
    let mut filter = ui
        .data(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    let counts = [
        app.vault.items.len(),
        app.vault.logins.views.len(),
        app.vault.pins.len(),
    ];
    widgets::row(ui, 28.0, |ui| {
        let tokens = format!("Tokens {}", counts[0]);
        let logins = format!("Logins {}", counts[1]);
        let pins = format!("Pins {}", counts[2]);
        widgets::segmented(
            ui,
            &mut part,
            &[
                (Part::Tokens, tokens.as_str()),
                (Part::Logins, logins.as_str()),
                (Part::Pins, pins.as_str()),
            ],
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::search_field(ui, &mut filter, "Filter…", 200.0);
        });
    });
    ui.data_mut(|data| {
        data.insert_temp(key, part.index());
        data.insert_temp(search_id, filter.clone());
    });
    ui.add_space(theme::SM);
    let needle = filter.to_lowercase();
    let form = form_height(part);
    let height = (ui.available_height() - form - theme::SM).max(60.0);
    match part {
        Part::Tokens => super::tokens_rows(app, ui, height, &needle),
        Part::Logins => vault_logins::rows(app, ui, height, &needle),
        Part::Pins => super::pins_rows(app, ui, height, &needle),
    }
    ui.add_space(theme::SM);
    ui.separator();
    ui.add_space(theme::SM);
    ui.spacing_mut().item_spacing.y = 4.0;
    match part {
        Part::Tokens => super::tokens_form(app, ui),
        Part::Logins => vault_logins::form(app, ui),
        Part::Pins => super::pins_form(app, ui),
    }
}

/// A header-less table of 30 pt rows: the name column takes what is left and
/// `fixed` are the widths of the columns after it.
pub(in crate::screens) fn table(
    ui: &mut egui::Ui,
    id: &str,
    (height, count): (f32, usize),
    (empty, fixed): (&str, &[f32]),
    fill: impl FnMut(egui_extras::TableRow<'_, '_>),
) {
    if count == 0 {
        widgets::caption(ui, empty);
        ui.allocate_space(egui::vec2(0.0, (height - 20.0).max(0.0)));
        return;
    }
    let mut table = widgets::table(ui, id)
        .striped(true)
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(120.0).clip(true));
    for width in fixed {
        table = table.column(Column::exact(*width).clip(true));
    }
    let mut fill = fill;
    table.body(|body| body.rows(TABLE_ROW, count, &mut fill));
}
