//! Disks › Activity: throughput, busy time, response time and temperature over time. Frozen API
//! (Add-on M0). Package D4 fills in the bodies; the signatures do not change.
//!
//! **Stub.** `ui` draws one caption, `spark` draws nothing, and `now` and the series answer from the
//! fake history when the screen was built with `for_tests` or `fake`. No recorder thread exists.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use eframe::egui;
use sweeploom_disks::DiskId;
use sweeploom_disks::activity::DiskPoint;
use sweeploom_disks::activity::fake::fake_history;
use sweeploom_history::tiered::Tiered;

use super::DisksView;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::widgets;

/// State of the Activity tab: the recorder handle and the view state (package D4).
pub(crate) struct Activity {
    /// Fake series for shots and tests; empty for the real screen until the recorder lands.
    history: Vec<(String, Tiered<DiskPoint>)>,
    fast: bool,
    focus: Option<(Option<DiskId>, Option<Pane>)>,
}

impl Activity {
    /// Nothing started; the recorder starts on the first `tick` (package D4).
    pub(crate) fn new() -> Self {
        Self {
            history: Vec::new(),
            fast: false,
            focus: None,
        }
    }

    /// Fake history, no threads, no files.
    pub(crate) fn for_tests() -> Self {
        Self::fake()
    }

    /// Fake history for shots: 28 days of hours, 24 hours of minutes, 120 live seconds.
    pub(crate) fn fake() -> Self {
        Self {
            history: fake_history(),
            ..Self::new()
        }
    }

    /// True while a recorder thread exists. The stub never starts one.
    pub(crate) fn is_recording(&self) -> bool {
        false
    }
}

/// A pane of the Activity tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    /// Top apps by I/O.
    Apps,
    /// Temperature history.
    Temperature,
    /// Used space and the fill forecast.
    Space,
}

/// One disk now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DiskNow {
    /// Series key.
    pub key: String,
    /// Name to show.
    pub label: String,
    /// Bytes read per second.
    pub read_bps: f64,
    /// Bytes written per second.
    pub write_bps: f64,
    /// Busy share, 0 to 100.
    pub busy_pct: Option<f32>,
    /// Average response in ms.
    pub resp_ms: Option<f32>,
    /// Temperature in Celsius.
    pub temp_c: Option<i16>,
    /// Last 60 points of read + write.
    pub spark: Vec<f32>,
}

/// Every disk now.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ActivityNow {
    /// Per disk.
    pub disks: Vec<DiskNow>,
    /// Total read rate.
    pub read_bps: f64,
    /// Total write rate.
    pub write_bps: f64,
    /// The numbers are old (the recorder stopped or is paused).
    pub stale: bool,
}

/// Once a frame: gate levels, the recorder and the repaint while live.
pub(crate) fn tick(_app: &mut SweepLoomApp, _ctx: &egui::Context) {}

/// The Activity tab.
pub(crate) fn ui(_app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::caption(ui, "How hard your disks work, now and over time.");
}

/// The platform has disk counters (the Mac App Store edition hides the tab when sysinfo gives none).
pub(crate) fn available(_app: &SweepLoomApp) -> bool {
    true
}

/// The Activity tab is on screen: full process samples and the one-second cadence.
pub(crate) fn wants_live(app: &SweepLoomApp) -> bool {
    app.nav == Nav::Disks && app.disks.view == DisksView::Activity
}

/// The Disk modal's Activity tab wants one-second reads (or no longer does).
pub(crate) fn want_fast(app: &mut SweepLoomApp, on: bool) {
    app.disks.activity.fast = on;
}

/// Open the tab on a disk and a pane (the Health link, a spark click).
pub(crate) fn focus(app: &mut SweepLoomApp, disk: Option<&DiskId>, pane: Option<Pane>) {
    app.disks.activity.focus = Some((disk.cloned(), pane));
}

/// A 64 x 18 spark of the last ten minutes in `rect`. The stub draws nothing and only reserves the
/// space, so a card can already call it.
pub(crate) fn spark(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    _app: &SweepLoomApp,
    disk: &DiskId,
) -> egui::Response {
    ui.interact(
        rect,
        egui::Id::new(("disk-spark", &disk.unique)),
        egui::Sense::click(),
    )
}

fn secs_of(point: &DiskPoint) -> f64 {
    f64::from(point.secs.max(1))
}

/// Every disk now, from the newest live point.
pub(crate) fn now(app: &SweepLoomApp) -> ActivityNow {
    let history = &app.disks.activity.history;
    let disks: Vec<DiskNow> = history
        .iter()
        .filter_map(|(key, tiered)| {
            let last = tiered.fast.iter().last()?;
            let label = app
                .disks
                .data
                .snapshot()
                .and_then(|s| s.disks.iter().find(|d| &d.id.unique == key))
                .map_or_else(|| key.clone(), |d| d.model.clone());
            let spark = tiered
                .fast
                .iter()
                .rev()
                .take(60)
                .map(|p| (p.read + p.write) as f32)
                .collect();
            Some(DiskNow {
                key: key.clone(),
                label,
                read_bps: last.read as f64 / secs_of(last),
                write_bps: last.write as f64 / secs_of(last),
                busy_pct: Some(f32::from(last.busy_permille) / 10.0),
                resp_ms: Some(last.resp_us as f32 / 1000.0),
                temp_c: (last.temp_c != sweeploom_disks::activity::NO_TEMP)
                    .then_some(i16::from(last.temp_c)),
                spark,
            })
        })
        .collect();
    ActivityNow {
        read_bps: disks.iter().map(|d| d.read_bps).sum(),
        write_bps: disks.iter().map(|d| d.write_bps).sum(),
        stale: disks.is_empty(),
        disks,
    }
}

/// `(unix seconds, read bytes/s, write bytes/s)` over the last `secs` seconds of one disk, or the sum
/// of all disks when `disk` is `None`. Live points up to two minutes, minute points beyond.
pub(crate) fn disk_series(
    app: &SweepLoomApp,
    disk: Option<&str>,
    secs: u32,
) -> Vec<(f64, Option<f32>, Option<f32>)> {
    let mut out: Vec<(f64, f32, f32)> = Vec::new();
    for (key, tiered) in &app.disks.activity.history {
        if disk.is_some_and(|wanted| wanted != key) {
            continue;
        }
        let ring = if secs <= 120 {
            &tiered.fast
        } else {
            &tiered.minute
        };
        let newest = ring.iter().last().map_or(0, |p| p.at);
        for (index, point) in ring.since(newest.saturating_sub(secs)).enumerate() {
            let (read, write) = (
                point.read as f32 / secs_of(point) as f32,
                point.write as f32 / secs_of(point) as f32,
            );
            match out.get_mut(index) {
                Some(slot) => {
                    slot.1 += read;
                    slot.2 += write;
                }
                None => out.push((f64::from(point.at), read, write)),
            }
        }
    }
    out.into_iter()
        .map(|(t, r, w)| (t, Some(r), Some(w)))
        .collect()
}

/// Used and total bytes of the volume mounted at `mount` over `days` days, hourly. The stub has none.
pub(crate) fn volume_series(
    _app: &SweepLoomApp,
    _mount: &Path,
    _days: u32,
) -> Vec<(f64, u64, u64)> {
    Vec::new()
}

/// Volumes were read: record at most one point per volume per hour (package D4).
pub(crate) fn on_volumes(_act: &mut Activity, _volumes: &[(PathBuf, u64, u64)], _now_ms: u64) {}

/// Window closing: save the rings (package D4).
pub(crate) fn on_exit(_app: &mut SweepLoomApp) {}

#[cfg(test)]
mod tests;
