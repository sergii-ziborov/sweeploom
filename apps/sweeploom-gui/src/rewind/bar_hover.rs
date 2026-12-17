//! The tooltip card over the track. It reads only what the bar already holds:
//! hovering never asks the worker to build a moment.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, RichText};
use sweeploom_rewind::{Event, EventKind, Level};

use super::binning::{Bins, Marker};
use super::paint;
use crate::format::format_bytes;
use crate::rewind::clock;
use crate::theme;

/// Events listed before "+ N more".
const MAX_EVENTS: usize = 4;
/// Columns on each side of the pointer that count as "on the marker".
pub(super) const REACH: usize = 3;

/// What the card says.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Card {
    /// `14:03:12 · 2 m 14 s ago`.
    pub title: String,
    /// CPU, memory and network of the frame under the pointer.
    pub lines: Vec<String>,
    /// Up to four events near the pointer.
    pub events: Vec<(Marker, String)>,
    /// Events beyond the listed ones.
    pub more: usize,
    /// Muted notes: gaps, the tray, merged detail, the memory cap.
    pub notes: Vec<String>,
}

/// Facts about the machine and the timeline the card needs besides the bins.
pub(super) struct Facts {
    /// Wall clock.
    pub now: SystemTime,
    /// Installed memory, bytes. 0 when unknown.
    pub total_memory: u64,
    /// Frames from here on are kept as sampled.
    pub fast_from: Option<u64>,
    /// The memory cap dropped everything older than this.
    pub cut_by_cap: Option<u64>,
    /// "32 MB".
    pub cap_label: &'static str,
    /// The settings that decide what is recorded in the tray.
    pub tray: TrayFacts,
}

/// The settings behind a "hidden in the tray" gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct TrayFacts {
    /// In the tray = Keep, with the timeline on: the tray is sampled on its own.
    pub keep: bool,
    /// Watch is on.
    pub watch_live: bool,
    /// Watch may run in the background.
    pub watch_background: bool,
}

/// Why a stretch hidden in the tray holds no frames, from the settings.
///
/// With Keep the timeline samples the tray itself, so Watch's settings are not
/// the cause: a gap there means a sample did not arrive.
pub(super) fn tray_gap_text(tray: TrayFacts) -> String {
    if tray.keep {
        return "Not recorded: hidden in the tray and no sample arrived (the app was busy)."
            .to_owned();
    }
    let watch = if !tray.watch_live {
        "Watch off"
    } else if !tray.watch_background {
        "Watch in background off"
    } else {
        return "Not recorded: hidden in the tray with In the tray not set to Keep.".to_owned();
    };
    format!("Not recorded: hidden in the tray with {watch} and In the tray not set to Keep.")
}

fn time_of(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

/// The words for one event.
pub(super) fn event_line(event: &Event) -> String {
    let label = &event.label;
    match event.kind {
        EventKind::Alert(level) => {
            let level = match level {
                Level::High => "High",
                Level::Medium => "Medium",
                Level::Low => "Low",
            };
            format!("{level} \u{b7} {label}")
        }
        EventKind::ListenOpen => format!("{label} opened"),
        EventKind::ListenClose => format!("{label} closed"),
        EventKind::SessionStart => format!("{label} started"),
        EventKind::SessionEnd => format!("{label} ended"),
        _ => label.to_string(),
    }
}

/// Build the card for the pointer at `ms`, over column `col`.
pub(super) fn card(bins: &Bins, (ms, col): (u64, usize), facts: &Facts) -> Card {
    let point = bins.point_at(ms);
    let at = point.map_or(ms, |point| point.at_ms);
    let ago = facts.now.duration_since(time_of(at)).unwrap_or_default();
    let mut card = Card {
        title: format!("{} \u{b7} {} ago", clock::hms(time_of(at)), clock::ago(ago)),
        ..Card::default()
    };
    if let Some(point) = point {
        card.lines.push(format!("CPU {} %", point.cpu));
        card.lines.push(if facts.total_memory > 0 {
            format!(
                "Memory {} % of {}",
                point.mem,
                format_bytes(facts.total_memory)
            )
        } else {
            format!("Memory {} %", point.mem)
        });
        card.lines
            .push(format!("Network {}/s", format_bytes(point.net_bps as u64)));
    }
    let hidden = bins.hidden_at(ms);
    if bins.gap_at(ms) && hidden {
        card.notes.push(tray_gap_text(facts.tray));
    } else if bins.gap_at(ms) {
        card.notes.push(
            "Not recorded: SweepLoom took no samples here (another screen with Watch off, or the app was busy)."
                .to_owned(),
        );
    } else if hidden {
        card.notes
            .push("Window was in the tray (light samples only)".to_owned());
    } else if point.is_none() {
        card.notes
            .push("Nothing recorded this far back.".to_owned());
    }
    if facts.cut_by_cap.is_some_and(|cut| ms < cut) {
        card.notes.push(format!(
            "Older moments dropped to stay under {}",
            facts.cap_label
        ));
    }
    let near = bins.events_near(col, REACH);
    for event in near.iter().take(MAX_EVENTS) {
        if let Some(marker) = Marker::of(event.kind) {
            card.events.push((marker, event_line(event)));
        }
    }
    card.more = near.len().saturating_sub(MAX_EVENTS);
    if let Some(bin) = bins.cols.get(col).filter(|bin| bin.churn > 0) {
        card.notes
            .push(format!("{} processes started or exited", bin.churn));
    }
    if facts.fast_from.is_some_and(|from| ms < from) {
        card.notes.push(
            "5-s detail: very short processes and connections show as markers only".to_owned(),
        );
    }
    card
}

/// Paint `card` into a tooltip `ui`, 260 wide.
pub(super) fn show(ui: &mut egui::Ui, card: &Card) {
    ui.set_width(260.0);
    ui.label(RichText::new(&card.title).size(13.0).strong());
    for line in &card.lines {
        ui.label(RichText::new(line).size(12.5));
    }
    for (marker, text) in &card.events {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
            paint::marker(
                ui.painter(),
                rect.center(),
                *marker,
                paint::marker_color(ui, *marker),
            );
            ui.add(egui::Label::new(RichText::new(text).size(12.5)).truncate());
        });
    }
    if card.more > 0 {
        ui.label(
            RichText::new(format!("+ {} more", card.more))
                .size(12.0)
                .color(theme::muted(ui)),
        );
    }
    for note in &card.notes {
        ui.add(egui::Label::new(RichText::new(note).size(11.5).color(theme::muted(ui))).wrap());
    }
}
