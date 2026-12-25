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
    let model = super::inventory_detail::DetailModel {
        glyph: crate::icons::Glyph::History,
        title: startup_rows::display_name(&row.entry),
        subtitle: row.entry.name.clone(),
        status: Some(
            if row.process.is_some() {
                "Running"
            } else if row.entry.enabled {
                "Enabled"
            } else {
                "Disabled"
            }
            .to_owned(),
        ),
        chips: vec![
            (
                row.entry.source.label().to_owned(),
                crate::theme::Tone::Info,
            ),
            (
                row.entry.scope.label().to_owned(),
                crate::theme::Tone::Muted,
            ),
        ],
        executable: row.executable.clone(),
    };
    let mut tab = app.startup.detail_tab;
    super::inventory_detail::show(
        ui,
        "startup-item-details",
        &mut open,
        &model,
        &mut tab,
        |ui, tab, section| match section {
            super::inventory_detail::DetailSection::Body => match tab {
                view::DetailTab::Overview => {
                    crate::widgets::caption(
                        ui,
                        "Read-only system inventory. No startup setting is changed here.",
                    );
                    ui.add_space(crate::theme::MD);
                    overview(ui, &row);
                }
                view::DetailTab::Resources => {
                    ui.strong("Current process resources");
                    ui.add_space(crate::theme::SM);
                    view::resources(ui, app, row.process.as_ref(), false);
                }
            },
            super::inventory_detail::DetailSection::Footer => {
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
            }
        },
    );
    app.startup.detail_tab = tab;
    if !open {
        app.startup.selected = None;
    }
}

fn overview(ui: &mut egui::Ui, row: &StartupRow) {
    if let Some(description) = row
        .entry
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty() && !text.starts_with("Starts from "))
    {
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
