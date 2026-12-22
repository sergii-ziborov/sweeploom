//! The Explorer toolbar: the scan root, Scan or Stop, saved scans and the List | Map switch.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::{theme, widgets};

/// Height of the root field, the same as the buttons beside it.
const FIELD_H: f32 = 28.0;

/// Draw the card. `map` is the List | Map switch.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, map: &mut bool) {
    let mut saved = None;
    let width = (ui.available_width() * 0.4).min(360.0);
    widgets::toolbar(ui, |ui| {
        ui.spacing_mut().interact_size.y = FIELD_H;
        widgets::search_field(ui, &mut app.scan_root, "Folder or drive to scan", width);
        crate::folder_access_ui::explorer_picker(app, ui);
        if app.scan_rx.is_some() {
            if widgets::danger_button(ui, "Stop", true).clicked() {
                app.stop_scan();
            }
        } else if widgets::primary_button(ui, "Scan").clicked() {
            app.run_scan();
        }
        ui.add(egui::Separator::default().vertical().spacing(theme::MD));
        saved = saved_scans(app, ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::segmented(ui, map, &[(false, "List"), (true, "Map")]);
        });
    });
    if let Some(index) = saved {
        crate::disk_history::open_scan(app, index);
    }
}

/// The "Saved scans" button and its menu. The index of the scan picked, if any.
fn saved_scans(app: &mut SweepLoomApp, ui: &mut egui::Ui) -> Option<usize> {
    let empty = app.scan_history.scans().is_empty();
    let button = widgets::button(ui, "Saved scans \u{25be}", !empty);
    let button = if empty {
        button.on_disabled_hover_text("No saved scans yet")
    } else {
        button
    };
    let mut picked = None;
    let mut all = false;
    egui::Popup::menu(&button).show(|ui| {
        for (index, scan) in app.scan_history.scans().iter().enumerate().rev() {
            let caption = format!(
                "{} \u{b7} {}",
                crate::scan_history::timestamp(scan.at),
                crate::format::short_path(&scan.report.root)
            );
            if ui
                .add_enabled(app.scan_rx.is_none(), egui::Button::new(caption))
                .clicked()
            {
                picked = Some(index);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("All saved scans\u{2026}").clicked() {
            all = true;
            ui.close();
        }
    });
    if all {
        app.go(crate::nav::Dest::DiskScans);
    }
    picked
}
