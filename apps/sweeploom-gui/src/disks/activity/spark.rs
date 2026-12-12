//! The 64 x 18 spark on a Drives card: read plus write of the last ten minutes. A click opens the
//! Activity tab on that disk (the card does the switching).
//!
//! The rate goes into the tooltip ("4.2 MB/s"); a disk under 100 KB/s shows the word "idle" in the
//! spark's place, since a flat line says nothing.

use eframe::egui::{self, Align2, FontId, Rect, Sense};
use sweeploom_disks::DiskId;

use super::series::Rings;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets;

/// Under this many bytes a second the disk counts as idle.
const IDLE_BPS: f32 = 100_000.0;

/// Read plus write per second over the last ten minutes: the live points when they cover the last
/// two minutes, else the minute points.
pub(super) fn ten_minutes(rings: &Rings, now: u32) -> Vec<f32> {
    let rate = |p: &sweeploom_disks::activity::DiskPoint| {
        (p.read + p.write) as f32 / f32::from(p.secs.max(1))
    };
    let live: Vec<f32> = rings
        .fast
        .since(now.saturating_sub(600))
        .filter(|p| p.secs > 0)
        .map(rate)
        .collect();
    if live.len() >= 30 {
        return live;
    }
    rings
        .minute
        .since(now.saturating_sub(600))
        .filter(|p| p.secs > 0)
        .map(rate)
        .collect()
}

/// Draw the spark in `rect` and return its click response.
pub(super) fn draw(
    ui: &mut egui::Ui,
    rect: Rect,
    app: &SweepLoomApp,
    disk: &DiskId,
) -> egui::Response {
    let response = ui.interact(
        rect,
        egui::Id::new(("disk-spark", &disk.unique)),
        Sense::click(),
    );
    let act = &app.disks.activity;
    let Some(rings) = act
        .series
        .iter()
        .find(|r| r.key == disk.unique || r.info.number == Some(disk.number))
    else {
        return response;
    };
    let values = ten_minutes(rings, act.clock());
    let Some(latest) = values.last().copied() else {
        return response;
    };
    let tip = if latest < IDLE_BPS {
        "Idle. Click for the activity of this disk.".to_owned()
    } else {
        format!(
            "{}/s read and written. Click for the activity of this disk.",
            format_bytes(latest as u64)
        )
    };
    if latest < IDLE_BPS {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "idle",
            FontId::proportional(11.0),
            theme::muted(ui),
        );
    } else {
        let top = values.iter().copied().fold(IDLE_BPS, f32::max);
        widgets::paint_series(ui, rect, &values, 0.0, top, theme::tone(ui, Tone::Info));
    }
    widgets::pointer(response).on_hover_text(tip)
}
