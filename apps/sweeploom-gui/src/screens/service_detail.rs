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
    let max_size = ui.ctx().content_rect().size() - egui::vec2(96.0, 96.0);
    egui::Window::new(egui::RichText::new(&row.service.display_name).strong())
        .id(egui::Id::new("service-item-details"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(640.0, 480.0))
        .min_size(egui::vec2(320.0, 260.0))
        .max_size(max_size)
        .show(ui.ctx(), |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::widgets::status_pill(ui, row.service.status.label());
                crate::widgets::pill(
                    ui,
                    row.service.start_type.label(),
                    crate::theme::Tone::Info,
                );
                if row.shared_host {
                    crate::widgets::pill(ui, "Shared host", crate::theme::Tone::Caution);
                }
            });
            ui.add_space(crate::theme::XS);
            crate::widgets::caption(
                ui,
                "Read-only service metadata. Start, stop and configuration controls are intentionally absent.",
            );
            ui.add_space(crate::theme::MD);
            view::detail_tabs(ui, &mut app.services.detail_tab);
            ui.add_space(crate::theme::SM);
            egui::ScrollArea::vertical()
                .id_salt("service-details-scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .max_height(350.0)
                .show(ui, |ui| match app.services.detail_tab {
                    view::DetailTab::Overview => overview(ui, &row),
                    view::DetailTab::Resources => {
                        ui.strong(if row.shared_host {
                            "Shared host resources · host total"
                        } else {
                            "Current host resources"
                        });
                        ui.add_space(crate::theme::SM);
                        view::resources(ui, app, row.host.as_ref(), row.shared_host);
                    }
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

fn overview(ui: &mut egui::Ui, row: &ServiceRow) {
    crate::widgets::card(ui, |ui| {
        ui.strong("What this service does");
        ui.add_space(crate::theme::XS);
        if row.service.description.is_empty() {
            crate::widgets::caption(
                ui,
                "Windows did not provide a description for this service.",
            );
        } else {
            ui.label(&row.service.description);
        }
        if let Some(explanation) = sweeploom_inventory::service_explanation(&row.service.name) {
            ui.add_space(crate::theme::XS);
            crate::widgets::caption(ui, format!("SweepLoom: {explanation}"));
        }
    });
    ui.add_space(crate::theme::SM);
    view::field(ui, "Service name", &row.service.name);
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
    ui.add_space(crate::theme::XS);
    crate::widgets::card(ui, |ui| {
        ui.strong("Binary command");
        ui.add_space(crate::theme::XS);
        let command = if row.command.is_empty() {
            "Unavailable"
        } else {
            &row.command
        };
        ui.add(egui::Label::new(egui::RichText::new(command).monospace()).wrap());
    });
}
