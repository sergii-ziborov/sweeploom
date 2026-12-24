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
    let mut chips = vec![(
        row.service.start_type.label().to_owned(),
        crate::theme::Tone::Info,
    )];
    if row.shared_host {
        chips.push(("Shared host".to_owned(), crate::theme::Tone::Caution));
    }
    let model = super::inventory_detail::DetailModel {
        glyph: crate::icons::Glyph::Sessions,
        title: row.service.display_name.clone(),
        subtitle: row.service.name.clone(),
        status: Some(row.service.status.label().to_owned()),
        chips,
        executable: row.host.as_ref().and_then(|host| host.exe.clone()),
    };
    let mut tab = app.services.detail_tab;
    super::inventory_detail::show(
        ui,
        "service-item-details",
        &mut open,
        &model,
        &mut tab,
        |ui, tab, section| match section {
            super::inventory_detail::DetailSection::Body => match tab {
                view::DetailTab::Overview => {
                    crate::widgets::caption(
                        ui,
                        "Read-only service metadata. Start, stop and configuration controls are intentionally absent.",
                    );
                    ui.add_space(crate::theme::MD);
                    overview(ui, &row);
                }
                view::DetailTab::Resources => {
                    ui.strong(if row.shared_host {
                        "Shared host resources · host total"
                    } else {
                        "Current host resources"
                    });
                    ui.add_space(crate::theme::SM);
                    view::resources(ui, app, row.host.as_ref(), row.shared_host);
                }
            },
            super::inventory_detail::DetailSection::Footer => {
                if let Some(host) = &row.host
                    && crate::widgets::pointer(ui.button("Open Host Process")).clicked()
                {
                    view::open_process(app, host);
                }
            }
        },
    );
    app.services.detail_tab = tab;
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
