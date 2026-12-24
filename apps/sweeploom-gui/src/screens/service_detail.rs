//! Detailed Windows service metadata and honestly attributed host resources.

use eframe::egui;

use super::inventory_view as view;
use super::services_rows::ServiceRow;
use crate::app::SweepLoomApp;

pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, rows: &[ServiceRow]) {
    let Some(name) = app.services.selected.clone() else {
        return;
    };
    let Some(row) = rows.iter().find(|row| row.service.name == name).cloned() else {
        app.services.selected = None;
        return;
    };
    let mut open = true;
    egui::Window::new("Service details")
        .id(egui::Id::new("service-item-details"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(590.0)
        .max_width(700.0)
        .show(ui.ctx(), |ui| {
            ui.heading(&row.service.display_name);
            if row.shared_host {
                crate::widgets::caption(
                    ui,
                    "Shared host resources · host total. Other services use this same PID; values are not exclusive to this service.",
                );
            }
            crate::widgets::caption(
                ui,
                "Read-only service metadata. Start, stop and configuration controls are intentionally absent.",
            );
            ui.add_space(crate::theme::MD);
            egui::ScrollArea::vertical()
                .id_salt("service-details-scroll")
                .max_height(540.0)
                .show(ui, |ui| {
                    view::field(ui, "Service name", &row.service.name);
                    view::field(ui, "Display name", &row.service.display_name);
                    view::field(ui, "Status", row.service.status.label());
                    view::field(ui, "Start type", row.service.start_type.label());
                    view::field(
                        ui,
                        "Host PID",
                        if row.service.pid == 0 {
                            "—".to_owned()
                        } else {
                            row.service.pid.to_string()
                        },
                    );
                    view::field(
                        ui,
                        "Account",
                        if row.service.account.is_empty() {
                            "Unavailable"
                        } else {
                            &row.service.account
                        },
                    );
                    view::field(
                        ui,
                        "Dependencies",
                        if row.service.dependencies.is_empty() {
                            "None reported".to_owned()
                        } else {
                            row.service.dependencies.join(", ")
                        },
                    );
                    view::field(
                        ui,
                        "Binary command",
                        if row.command.is_empty() {
                            "Unavailable"
                        } else {
                            &row.command
                        },
                    );
                    ui.separator();
                    ui.strong("What this service does");
                    ui.add_space(crate::theme::SM);
                    if row.service.description.is_empty() {
                        crate::widgets::caption(ui, "Windows did not provide a description for this service.");
                    } else {
                        ui.label(&row.service.description);
                    }
                    if let Some(explanation) = sweeploom_inventory::service_explanation(&row.service.name) {
                        ui.add_space(crate::theme::SM);
                        crate::widgets::caption(ui, format!("SweepLoom: {explanation}"));
                    }
                    ui.add_space(crate::theme::MD);
                    ui.separator();
                    ui.strong(if row.shared_host {
                        "Shared host resources · host total"
                    } else {
                        "Current host resources"
                    });
                    ui.add_space(crate::theme::SM);
                    view::resources(ui, app, row.host.as_ref(), row.shared_host);
                });
            ui.add_space(crate::theme::MD);
            if let Some(host) = &row.host
                && crate::widgets::pointer(ui.button("Open Host Process")).clicked()
            {
                view::open_process(app, host);
            }
        });
    if !open {
        app.services.selected = None;
    }
}
