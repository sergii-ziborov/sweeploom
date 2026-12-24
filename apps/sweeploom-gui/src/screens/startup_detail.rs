//! Startup source, command and live-resource details.

use eframe::egui;

use super::inventory_view as view;
use super::startup_rows::{self, StartupRow};
use crate::app::SweepLoomApp;

pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, rows: &[StartupRow]) {
    let Some(id) = app.startup.selected.clone() else {
        return;
    };
    let Some(row) = rows.iter().find(|row| row.entry.id == id).cloned() else {
        app.startup.selected = None;
        return;
    };
    let mut open = true;
    let title = startup_rows::display_name(&row.entry);
    let max_size = ui.ctx().content_rect().size() - egui::vec2(96.0, 96.0);
    egui::Window::new(egui::RichText::new(title).strong())
        .id(egui::Id::new("startup-item-details"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(620.0, 470.0))
        .min_size(egui::vec2(320.0, 260.0))
        .max_size(max_size)
        .show(ui.ctx(), |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::widgets::status_pill(
                    ui,
                    if row.entry.enabled {
                        "Enabled"
                    } else {
                        "Disabled"
                    },
                );
                if row.process.is_some() {
                    crate::widgets::status_pill(ui, "Running");
                }
                crate::widgets::pill(ui, row.entry.source.label(), crate::theme::Tone::Info);
                crate::widgets::pill(ui, row.entry.scope.label(), crate::theme::Tone::Muted);
            });
            ui.add_space(crate::theme::XS);
            crate::widgets::caption(
                ui,
                "Read-only system inventory. No startup setting is changed here.",
            );
            ui.add_space(crate::theme::MD);
            view::detail_tabs(ui, &mut app.startup.detail_tab);
            ui.add_space(crate::theme::SM);
            egui::ScrollArea::vertical()
                .id_salt("startup-details-scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .max_height(350.0)
                .show(ui, |ui| match app.startup.detail_tab {
                    view::DetailTab::Overview => overview(ui, &row),
                    view::DetailTab::Resources => {
                        ui.strong("Current process resources");
                        ui.add_space(crate::theme::SM);
                        view::resources(ui, app, row.process.as_ref(), false);
                    }
                });
            ui.add_space(crate::theme::MD);
            ui.horizontal_wrapped(|ui| {
                if let Some(process) = &row.process
                    && crate::widgets::pointer(ui.button("Open Process")).clicked()
                {
                    view::open_process(app, process);
                }
                if let Some(path) = row.entry.path.clone().or_else(|| row.executable.clone())
                    && crate::widgets::pointer(ui.button(crate::platform::reveal_label())).clicked()
                {
                    view::open_location(app, path);
                }
            });
        });
    if !open {
        app.startup.selected = None;
    }
}

fn overview(ui: &mut egui::Ui, row: &StartupRow) {
    if let Some(description) = &row.entry.description {
        crate::widgets::card(ui, |ui| {
            ui.strong("About this entry");
            ui.add_space(crate::theme::XS);
            ui.label(description);
        });
        ui.add_space(crate::theme::SM);
    }
    view::field(ui, "Source", row.entry.source.label());
    view::field(ui, "Scope", row.entry.scope.label());
    view::field(
        ui,
        "State",
        if row.entry.enabled {
            "Enabled"
        } else {
            "Disabled"
        },
    );
    view::field(ui, "Source ID", &row.entry.id);
    if let Some(path) = &row.executable {
        view::field(ui, "Executable", crate::format::short_path(path));
    } else {
        view::field(ui, "Executable", "Unresolved; image names are not guessed");
    }
    ui.add_space(crate::theme::XS);
    crate::widgets::card(ui, |ui| {
        ui.strong("Command");
        ui.add_space(crate::theme::XS);
        let command = if row.command.is_empty() {
            "Unreadable or not provided by this source"
        } else {
            &row.command
        };
        ui.add(egui::Label::new(egui::RichText::new(command).monospace()).wrap());
    });
}
