//! Explorer: the saved scan of a folder or drive, as a tree, a filtered list or a map.

use eframe::egui;

use super::explorer_filter::Filter;
use super::{
    disk_map, explorer_actions, explorer_chips, explorer_summary, explorer_table, explorer_toolbar,
};
use crate::app::SweepLoomApp;
use crate::theme;

pub fn ui_storage(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    app.ensure_index();
    if app.native_cleanup.filter_moved() {
        app.selected_explorer.clear();
    }
    let mut map = disk_map::is_on(ui);
    explorer_toolbar::draw(app, ui, &mut map);
    disk_map::set_on(ui, map);
    crate::folder_access_ui::onboarding(app, ui);
    explorer_summary::line(app, ui);
    let tool = matches!(app.native_cleanup.filter(), Filter::Tool(_));
    let tight = crate::widgets::fit::page_tier(ui.ctx()) == crate::widgets::fit::Tier::Tight;
    if !tool && !tight {
        explorer_summary::unread(app, ui);
    }
    if app.inventory.is_none() {
        if app.scan_rx.is_none() {
            explorer_summary::no_scan(app, ui);
        }
        return;
    }
    if map {
        show_map(app, ui);
        return;
    }
    if app.native_cleanup.filter() == Filter::All
        && let Some(report) = app.inventory.as_ref()
    {
        disk_map::location(ui, &report.tree, &mut app.explorer_folder);
    }
    explorer_chips::draw(app, ui);
    footnote(app, ui);
    if !tool {
        explorer_actions::draw(app, ui);
    }
    body(app, ui);
}

fn show_map(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(report) = app.inventory.as_ref() else {
        return;
    };
    let volume = disk_map::volume_of(&report.root, &app.volumes);
    disk_map::show(ui, &report.tree, volume, &mut app.explorer_folder);
}

/// `Not split out in this scan: Gradle cache (inside ~/.gradle)`, quiet, under the chips.
fn footnote(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let filter = app.native_cleanup.filter();
    let note = app
        .native_cleanup
        .index()
        .and_then(|index| index.footnote(filter, &app.locations.home));
    if let Some(note) = note {
        crate::widgets::caption(ui, note);
        ui.add_space(theme::XS);
    }
}

/// The table of the chip that is on, and for a tool chip the tool's own objects below it.
fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let filter = app.native_cleanup.filter();
    match filter {
        Filter::Tool(_) => {
            explorer_table::draw(app, ui, filter, Some(compact_height()));
            crate::native_cleanup::tool_panel(app, ui);
        }
        Filter::AiModels => {
            explorer_table::draw(app, ui, filter, Some(compact_height()));
            models(app, ui);
        }
        Filter::Archives => {
            explorer_table::draw(app, ui, filter, Some(compact_height()));
            toolchains(app, ui);
        }
        _ => explorer_table::draw(app, ui, filter, None),
    }
}

/// A few disk rows above a tool's own table.
fn compact_height() -> f32 {
    crate::widgets::TABLE_ROW * 5.0
}

/// Rust toolchains are listed by rustup when asked for, never on their own. The read also
/// lists the large-data folders of the catalog, with rustup's own uninstall for each compiler.
fn toolchains(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        return;
    }
    if app.native_cleanup.tool_started() {
        crate::native_cleanup::tool_panel(app, ui);
        return;
    }
    ui.add_space(theme::SM);
    if crate::widgets::button(ui, "List Rust toolchains", true)
        .on_hover_text(
            "Asks rustup and reads the large-data folders once. Nothing lists them on its own.",
        )
        .clicked()
    {
        app.list_toolchains();
    }
}

/// Ollama's models are listed when asked for, never on their own.
fn models(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        return;
    }
    if app.native_cleanup.tool_started() {
        crate::native_cleanup::tool_panel(app, ui);
        return;
    }
    ui.add_space(theme::SM);
    if crate::widgets::button(ui, "List Ollama models", true)
        .on_hover_text(
            "Asks Ollama and reads the model folders once. Nothing lists them on its own.",
        )
        .clicked()
    {
        app.list_models();
    }
}
