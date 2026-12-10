//! Saved scans and path measurements, independent of live process history.

use crate::{app::SweepLoomApp, nav::Dest, theme, widgets};
use eframe::egui::{self, RichText};

#[path = "disk_history_view.rs"]
mod view;

pub(crate) fn history_link(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let link = RichText::new("Disk scans ›").size(12.5).color(theme::accent());
        if widgets::pointer(ui.add(egui::Label::new(link).sense(egui::Sense::click()))).clicked() {
            app.go(Dest::DiskScans);
        }
        ui.label(
            RichText::new(
                "· Measurements are saved locally. Change compares finished scans of the same kind.",
            )
            .size(12.5)
            .color(theme::muted(ui)),
        );
    });
    if let Some(error) = &app.scan_history.error {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("Scan history could not be saved or loaded: {error}"),
        );
    }
}

/// Show the newest saved Explorer scan when the map has nothing live yet.
pub(crate) fn recall_latest(app: &mut SweepLoomApp) {
    if app.inventory.is_some() || app.scan_rx.is_some() {
        return;
    }
    let Some(index) = app.scan_history.scans().len().checked_sub(1) else {
        return;
    };
    let Some(saved) = app.scan_history.scans().get(index).cloned() else {
        return;
    };
    app.scan_root = saved.report.root.display().to_string();
    app.scan_entries = saved.report.entries;
    app.scan_bytes = saved.report.tree.disk_bytes();
    app.inventory = Some(saved.report);
    app.inventory_at = Some(saved.at);
    app.inventory_cached = true;
    app.inventory_error = None;
}

pub(crate) fn open_scan(app: &mut SweepLoomApp, index: usize) {
    if app.scan_rx.is_some() {
        return;
    }
    let Some(saved) = app.scan_history.scans().get(index).cloned() else {
        return;
    };
    app.scan_root = saved.report.root.display().to_string();
    app.scan_entries = saved.report.entries;
    app.scan_bytes = saved.report.tree.disk_bytes();
    app.inventory = Some(saved.report);
    app.inventory_at = Some(saved.at);
    app.inventory_cached = true;
    app.inventory_error = None;
    app.selected_explorer.clear();
    app.expanded_explorer.clear();
    app.go(Dest::Explorer);
}

pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if let Some(error) = &app.scan_history.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    widgets::toolbar(ui, |ui| {
        widgets::search_field(
            ui,
            &mut app.disk_history_filter,
            "Find folder or object…",
            340.0,
        );
        if widgets::button(ui, "Clear", !app.disk_history_filter.is_empty()).clicked() {
            app.disk_history_filter.clear();
        }
        widgets::caption(ui, "Keeps 12 Explorer scans · 32 measurements per path");
    });
    view::layout(app, ui);
}
