//! Memory and Disk cards of the Overview, drawn at a fixed height per tier.
//!
//! Wide and tall: two cards side by side, the Memory card with its workload
//! bar and the Disk card with the largest measured places. Lower or narrower:
//! one card with a Memory / Disk switch.

use eframe::egui::{self, RichText};

use super::Pick;
use super::board;
use super::disk_card::{disk_body, scan_note};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::vitals::{Focus, Tab, Vital};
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
    let mut second = None;
    let hogs: Vec<_> = super::super::session_pressure::heaviest(app)
        .iter()
        .take(4)
        .map(|h| h.id)
        .collect();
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
            |ui| open = memory_body(ui, &memory, work.as_ref(), roomy, &hogs),
            |ui| second = disk_body(ui, &disk, &places, &help, roomy),
        );
    } else {
        let id = ui.id().with(SWITCH);
        let size = egui::vec2(ui.available_width(), cards);
        fit::card_fixed(ui, id, size, |ui| open = single(ui, &memory, &disk));
    }
    if let Some(pick) = second.or(open) {
        super::apply(app, pick);
    }
}

/// A click anywhere on the card that no inner element took.
pub(super) fn card_click(ui: &mut egui::Ui, id: &str, hover: &str) -> bool {
    let whole = ui.interact(ui.max_rect(), ui.id().with(id), egui::Sense::click());
    widgets::pointer(whole).on_hover_text(hover).clicked()
}

/// Index of the segment under a click on a bar drawn in `rect`.
///
/// Hit-tests the rects `segment_bar` drew, so a click lands on the segment
/// under the pointer. A click in a gap goes to the nearest segment to its left.
pub(super) fn segment_at(rect: egui::Rect, segments: &[Segment], x: f32) -> Option<usize> {
    let values: Vec<f64> = segments.iter().map(|s| s.value).collect();
    let rects = widgets::segment_rects(rect, &values, widgets::SEGMENT_GAP, widgets::SEGMENT_MIN_W);
    let mut hit = None;
    for (index, part) in rects.iter().enumerate() {
        match part {
            Some(part) if x < part.left() => break,
            Some(_) => hit = Some(index),
            None => {}
        }
    }
    hit
}

fn single(ui: &mut egui::Ui, memory: &Bar, disk: &Bar) -> Option<Pick> {
    let key = egui::Id::new(SWITCH);
    let shown_now = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    let clicked = card_click(ui, "mem-disk-card", "Open details");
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
    let vital = if shown_now == 0 {
        Vital::Memory
    } else {
        Vital::Disk
    };
    clicked.then_some(Pick::Vital(vital, None, Focus::None))
}

pub(super) fn title_row(ui: &mut egui::Ui, title: &str, aside: &str, help: &str) {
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

fn memory_body(
    ui: &mut egui::Ui,
    memory: &Bar,
    work: Option<&Bar>,
    roomy: bool,
    hogs: &[sweeploom_core::SessionId],
) -> Option<Pick> {
    let mut pick = card_click(ui, "memory-card", "Open memory details").then_some(Pick::Vital(
        Vital::Memory,
        None,
        Focus::None,
    ));
    ui.spacing_mut().item_spacing.y = 0.0;
    title_row(
        ui,
        "Memory",
        &memory.0,
        if roomy { MEMORY_HELP } else { "" },
    );
    ui.add_space(theme::SM);
    let width = ui.available_width().max(40.0);
    let bar = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, 12.0));
    widgets::segment_bar(ui, &memory.1, 12.0);
    let hit = ui.interact(bar, ui.id().with("memory-segments"), egui::Sense::click());
    if let Some(at) = widgets::pointer(hit)
        .clicked()
        .then(|| ui.ctx().pointer_interact_pos())
        .flatten()
    {
        let session = segment_at(bar, &memory.1, at.x).and_then(|i| hogs.get(i).copied());
        pick = Some(match session {
            Some(id) => Pick::Vital(Vital::Memory, Some(Tab::Apps), Focus::Session(id)),
            None => Pick::Vital(Vital::Memory, None, Focus::None),
        });
    }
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
    pick
}

#[cfg(test)]
#[path = "overview_fit_tests.rs"]
mod tests;
