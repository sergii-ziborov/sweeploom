//! The Disk card of the Overview: the volume bar, the scan note and the largest measured places.
//! A place row opens Disk › Locations on that place; the rest of the card opens the Disk modal.

use eframe::egui::{self, RichText};

use super::Pick;
use super::board::Place;
use super::fit_cards::{card_click, title_row};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::nav::Dest;
use crate::theme;
use crate::vitals::{Focus, Tab, Vital};
use crate::widgets::{self, Segment, legend_line};

type Bar = (String, Vec<Segment>);

pub(super) fn scan_note(app: &SweepLoomApp) -> String {
    let Some(scan) = app.scan_history.scans().last() else {
        return String::new();
    };
    let name = scan.report.root.file_name().map_or_else(
        || scan.report.root.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!(
        "Last Explorer scan: {name} · {}",
        crate::format::ago(crate::scan_history::now_ms(), scan.at)
    )
}

pub(super) fn disk_body(
    ui: &mut egui::Ui,
    disk: &Bar,
    places: &[Place],
    help: &str,
    roomy: bool,
) -> Option<Pick> {
    let card = card_click(ui, "disk-card", "Open disk details").then_some(Pick::Vital(
        Vital::Disk,
        None,
        Focus::None,
    ));
    ui.spacing_mut().item_spacing.y = 0.0;
    title_row(ui, "Disk", &disk.0, help);
    ui.add_space(theme::SM);
    widgets::segment_bar(ui, &disk.1, 12.0);
    ui.add_space(theme::SM);
    legend_line(ui, &disk.1);
    if !roomy {
        return card;
    }
    ui.add_space(theme::MD);
    if places.is_empty() {
        let mut open = None;
        widgets::row(ui, 24.0, |ui| {
            ui.label(
                RichText::new("Nothing measured yet.")
                    .size(12.5)
                    .color(theme::muted(ui)),
            );
            if widgets::link_chip(ui, "Open Cleanup").clicked() {
                open = Some(Pick::Dest(Dest::ProjectOutput));
            }
        });
        return open.or(card);
    }
    let max = places.first().map_or(1, |p| p.bytes).max(1);
    let mut open = None;
    for place in places {
        let rect = ui
            .available_rect_before_wrap()
            .with_max_y(ui.cursor().top() + 18.0);
        widgets::row(ui, 18.0, |ui| place_row(ui, place, max));
        if widgets::pointer(ui.interact(rect, ui.id().with(&place.path), egui::Sense::click()))
            .on_hover_ui(|ui| {
                ui.label(place.hover(crate::scan_history::now_ms()));
            })
            .clicked()
        {
            let path = std::path::PathBuf::from(&place.path);
            open = Some(Pick::Vital(
                Vital::Disk,
                Some(Tab::Locations),
                Focus::Path(path),
            ));
        }
    }
    open.or(card)
}

fn place_row(ui: &mut egui::Ui, place: &Place, max: u64) {
    let delta = place.delta.filter(|d| *d != 0);
    let width = (ui.available_width() - 190.0 - if delta.is_some() { 64.0 } else { 0.0 }).max(80.0);
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(RichText::new(&place.name).size(13.0)).truncate());
        },
    );
    widgets::meter(
        ui,
        place.bytes as f32 / max as f32,
        theme::series(ui, 0),
        80.0,
        6.0,
    );
    ui.label(RichText::new(format_bytes(place.bytes)).size(13.0));
    if let Some(delta) = delta {
        let tone = if delta > 0 {
            theme::Tone::Caution
        } else {
            theme::Tone::Ok
        };
        ui.label(
            RichText::new(crate::scan_history::signed_bytes(delta))
                .size(12.0)
                .color(theme::tone(ui, tone)),
        );
    }
}
