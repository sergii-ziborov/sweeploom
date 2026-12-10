//! Memory and Disk cards of the Overview, drawn at a fixed height per tier.
//!
//! Wide and tall: two cards side by side, the Memory card with its workload
//! bar and the Disk card with the largest measured places. Lower or narrower:
//! one card with a Memory / Disk switch.

use eframe::egui::{self, RichText};

use super::board::{self, Place};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::nav::Dest;
use crate::theme;
use crate::widgets::fit::{self, Tier};
use crate::widgets::{self, Segment, legend_line};

type Bar = (String, Vec<Segment>);

const SWITCH: &str = "overview-mem-disk";

/// Height of the Memory / Disk block per tier and width.
pub(super) fn height(tier: Tier, wide: bool) -> f32 {
    if wide && tier == Tier::Roomy {
        176.0
    } else {
        112.0
    }
}

/// The block, at the height the tier gives it.
pub(super) fn memory_disk(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    let wide = ui.available_width() >= 760.0;
    let memory = board::memory_segments(app, ui);
    let disk = board::disk_segments(app, ui);
    let cards = height(tier, wide);
    let mut open = None;
    if wide && tier != Tier::Tight {
        let roomy = tier == Tier::Roomy;
        let work = (roomy && !crate::edition::STORE).then(|| board::workload_segments(app, ui));
        let places = if roomy {
            board::largest(app, 3)
        } else {
            Vec::new()
        };
        let help = scan_note(app);
        fit::pair_fixed(
            ui,
            "overview-memory-disk",
            cards,
            |ui| memory_body(ui, &memory, work.as_ref(), roomy),
            |ui| open = disk_body(ui, &disk, &places, &help, roomy),
        );
    } else {
        let id = ui.id().with(SWITCH);
        let size = egui::vec2(ui.available_width(), cards);
        fit::card_fixed(ui, id, size, |ui| single(ui, &memory, &disk));
    }
    if let Some(dest) = open {
        app.go(dest);
    }
}

fn single(ui: &mut egui::Ui, memory: &Bar, disk: &Bar) {
    let key = egui::Id::new(SWITCH);
    let mut shown = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::row(ui, 28.0, |ui| {
        widgets::segmented(ui, &mut shown, &[(0, "Memory"), (1, "Disk")]);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let bar = if shown == 0 { memory } else { disk };
            ui.add(
                egui::Label::new(RichText::new(&bar.0).size(13.0).color(theme::muted(ui)))
                    .truncate(),
            );
        });
    });
    ui.data_mut(|data| data.insert_temp(key, shown));
    let bar = if shown == 0 { memory } else { disk };
    ui.add_space(theme::SM);
    widgets::segment_bar(ui, &bar.1, 12.0);
    ui.add_space(theme::SM);
    legend_line(ui, &bar.1);
}

fn title_row(ui: &mut egui::Ui, title: &str, aside: &str, help: &str) {
    widgets::row(ui, 20.0, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(title).size(13.5).strong());
        if !help.is_empty() {
            widgets::info_mark(ui, help);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = RichText::new(aside).size(13.0).color(theme::muted(ui));
            ui.add(egui::Label::new(text).truncate());
        });
    });
}

const MEMORY_HELP: &str = "Session slices are scaled from resident memory; shared pages make raw RSS add up past RAM in use.";

fn memory_body(ui: &mut egui::Ui, memory: &Bar, work: Option<&Bar>, roomy: bool) {
    ui.spacing_mut().item_spacing.y = 0.0;
    title_row(
        ui,
        "Memory",
        &memory.0,
        if roomy { MEMORY_HELP } else { "" },
    );
    ui.add_space(theme::SM);
    widgets::segment_bar(ui, &memory.1, 12.0);
    ui.add_space(theme::SM);
    legend_line(ui, &memory.1);
    if let Some(work) = work {
        ui.add_space(theme::MD);
        let muted = theme::muted(ui);
        widgets::row(ui, 16.0, |ui| {
            ui.label(
                RichText::new("Resident memory by workload")
                    .size(12.5)
                    .color(muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(&work.0).size(12.5).color(muted));
            });
        });
        ui.add_space(theme::XS);
        widgets::segment_bar(ui, &work.1, 12.0);
        ui.add_space(theme::SM);
        legend_line(ui, &work.1);
    } else if roomy {
        crate::edition::full_only_note(
            ui,
            "Memory by app and session needs process access the App Sandbox does not give.",
        );
    }
}

fn scan_note(app: &SweepLoomApp) -> String {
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

fn disk_body(
    ui: &mut egui::Ui,
    disk: &Bar,
    places: &[Place],
    help: &str,
    roomy: bool,
) -> Option<Dest> {
    ui.spacing_mut().item_spacing.y = 0.0;
    title_row(ui, "Disk", &disk.0, help);
    ui.add_space(theme::SM);
    widgets::segment_bar(ui, &disk.1, 12.0);
    ui.add_space(theme::SM);
    legend_line(ui, &disk.1);
    if !roomy {
        return None;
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
                open = Some(Dest::ProjectOutput);
            }
        });
        return open;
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
            open = Some(Dest::DiskScans);
        }
    }
    open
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
