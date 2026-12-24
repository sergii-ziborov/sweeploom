//! Startup source, command and live-resource details.

use eframe::egui;

use super::inventory_view as view;
use super::startup_rows::StartupRow;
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
    egui::Window::new("Startup item")
        .id(egui::Id::new("startup-item-details"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .max_width(680.0)
        .show(ui.ctx(), |ui| {
            ui.heading(&row.entry.name);
            crate::widgets::caption(
                ui,
                "Read-only system inventory. No startup setting is changed here.",
            );
            ui.add_space(crate::theme::MD);
            egui::ScrollArea::vertical()
                .id_salt("startup-details-scroll")
                .max_height(520.0)
                .show(ui, |ui| {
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
                    view::field(
                        ui,
                        "Command",
                        if row.command.is_empty() {
                            "Unreadable or not provided by this source"
                        } else {
                            &row.command
                        },
                    );
                    if let Some(path) = &row.executable {
                        view::field(ui, "Executable", crate::format::short_path(path));
                    } else {
                        view::field(ui, "Executable", "Unresolved; image names are not guessed");
                    }
                    if let Some(description) = &row.entry.description {
                        view::field(ui, "Description", description);
                    }
                    ui.separator();
                    ui.strong("Current process resources");
                    ui.add_space(crate::theme::SM);
                    view::resources(ui, app, row.process.as_ref(), false);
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
