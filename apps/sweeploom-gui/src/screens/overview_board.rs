//! Memory, disk and workload numbers for the Overview cards.

use eframe::egui;

use super::super::session_pressure;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::Segment;
pub(super) fn memory_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    let Some(snapshot) = &app.snapshot else {
        return ("—".into(), Vec::new());
    };
    let memory = snapshot.memory;
    let available = memory
        .available_bytes
        .max(memory.total_bytes.saturating_sub(memory.used_bytes));
    let in_use = memory.total_bytes.saturating_sub(available);
    let hogs = session_pressure::heaviest(app);
    let mut segments = Vec::new();
    let mut attributed = 0_u64;
    for (index, hog) in hogs.iter().take(4).enumerate() {
        let scaled = (hog.share.clamp(0.0, 1.0) as f64 * in_use as f64) as u64;
        attributed = attributed.saturating_add(scaled);
        segments.push(Segment {
            label: hog.title.clone(),
            value: scaled as f64,
            detail: format!("{} RSS", format_bytes(hog.rss)),
            // Ranked sessions: one hue, darker = larger (ordinal, not identity).
            color: theme::seq(ui, 1.0 - index as f32 * 0.22),
        });
    }
    segments.push(Segment {
        label: "Other in use".into(),
        value: in_use.saturating_sub(attributed) as f64,
        detail: format_bytes(in_use.saturating_sub(attributed)),
        color: theme::series_rest(ui),
    });
    segments.push(Segment {
        label: "Available".into(),
        value: available as f64,
        detail: format_bytes(available),
        color: theme::inset(ui),
    });
    (
        format!(
            "{} in use of {}",
            format_bytes(in_use),
            format_bytes(memory.total_bytes)
        ),
        segments,
    )
}

pub(super) fn disk_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    // The volume of the home folder: the same one the Disk free tile and the Disk modal show.
    let Some((mount, total, avail)) = crate::vitals::disk::home_volume(app) else {
        return ("No volume information".into(), Vec::new());
    };
    let used = total.saturating_sub(*avail);
    let review = crate::screens::review_bytes(app);
    let reclaim = review.map_or(0, |(bytes, _)| bytes.min(used));
    let review = review.filter(|(bytes, _)| *bytes > 0);
    let mut segments = vec![Segment {
        label: "Used".into(),
        value: used.saturating_sub(reclaim) as f64,
        detail: format_bytes(used.saturating_sub(reclaim)),
        color: theme::series(ui, 0),
    }];
    if let Some((_, complete)) = review {
        segments.push(Segment {
            label: "Project output".into(),
            value: reclaim as f64,
            detail: crate::format::format_bytes_bound(reclaim, complete),
            color: theme::series(ui, 1),
        });
    }
    segments.push(Segment {
        label: "Free".into(),
        value: *avail as f64,
        detail: format_bytes(*avail),
        color: theme::inset(ui),
    });
    (
        format!(
            "{} free of {} on {}",
            format_bytes(*avail),
            format_bytes(*total),
            crate::format::short_path(mount)
        ),
        segments,
    )
}

pub(super) use crate::vitals::places::{Place, largest};
pub(super) use crate::vitals::workload::workload_segments;

#[cfg(test)]
#[path = "overview_board_tests.rs"]
mod tests;
