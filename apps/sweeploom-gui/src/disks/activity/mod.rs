//! Disks › Activity: throughput, busy time, response time and temperature over time. Frozen API
//! (Add-on M0), filled in by package D4; the signatures did not change. A recorder thread (`recorder`) reads the disks' counters and keeps a fast ring (2 minutes), a
//! minute ring (24 h) and an hour ring (28 days) per disk, saved in `app_data/metrics/` (`store`).
//! The screen copies them once a frame (`lifecycle`) and draws toolbar, KPIs, chart, heatmap and
//! panes (`view`). Pure: `series`, `heat_model`, `forecast`; `for_tests`/`fake`: no thread.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_disks::DiskId;
use sweeploom_disks::activity::fake::fake_history;

use super::DisksView;
use crate::app::SweepLoomApp;
use crate::nav::Nav;

mod api;
mod apps;
mod chart;
mod forecast;
mod heat;
mod heat_model;
mod kpis;
mod lifecycle;
mod recorder;
mod series;
mod slot;
mod space;
mod spark;
mod state;
mod store;
mod temp;
mod thread;
mod timefmt;
mod toolbar;
mod view;
mod volumes;

#[cfg(debug_assertions)]
pub(crate) use heat_model::{Metric, Mode};
#[cfg(debug_assertions)]
pub(crate) use series::Range;
pub(crate) use state::{Tab, UiState};

#[cfg(test)]
mod fit_tests;
#[cfg(test)]
mod tests;

/// State of the Activity tab: the recorder handle, the copy of its rings and the view state.
pub(crate) struct Activity {
    /// Every disk's rings, copied from the recorder (or the fake history).
    series: Vec<series::Rings>,
    seen: u64,
    status: recorder::State,
    memory_only: bool,
    handle: Option<thread::Handle>,
    store: Option<store::Store>,
    volumes: Vec<volumes::VolSeries>,
    volumes_saved: Option<Instant>,
    inert: bool,
    started: bool,
    /// A fixed "now" in unix seconds: the end of the fake history. `None` reads the clock.
    now_s: Option<u32>,
    fast_at: Option<Instant>,
    /// Fake scans of C: (mount, unix ms, bytes) for shots, where the real archive is empty.
    fake_scans: Vec<(String, u64, u64)>,
    pub(crate) ui: UiState,
}

impl Activity {
    /// Nothing started; the recorder starts on the first `tick`.
    pub(crate) fn new() -> Self {
        Self {
            series: Vec::new(),
            seen: 0,
            status: recorder::State::Running,
            memory_only: false,
            handle: None,
            store: None,
            volumes: Vec::new(),
            volumes_saved: None,
            inert: false,
            started: false,
            now_s: None,
            fast_at: None,
            fake_scans: Vec::new(),
            ui: UiState::default(),
        }
    }

    /// Fake history, no threads, no files.
    pub(crate) fn for_tests() -> Self {
        Self::fake()
    }

    /// Fake history for shots: 28 days of hours, 24 hours of minutes, 120 live seconds, and 90
    /// days of used space for C:, D: and E:.
    pub(crate) fn fake() -> Self {
        let now = u32::try_from(sweeploom_disks::fake_data::NOW_MS / 1000).unwrap_or(0);
        let disks = sweeploom_disks::fake_data::disks();
        let series = fake_history()
            .into_iter()
            .zip(disks)
            .map(|((key, tiered), disk)| {
                let health = sweeploom_disks::fake_data::health(&disk.id);
                let info = series::Info {
                    local: format!("disk{}", disk.id.number),
                    name: disk.model.clone(),
                    number: Some(disk.id.number),
                    warn_c: health.as_ref().and_then(|h| h.temperature_warn_c),
                    crit_c: health.as_ref().and_then(|h| h.temperature_crit_c),
                    member: false,
                };
                series::Rings::from_tiered(key, info, &tiered)
            })
            .collect();
        Self {
            series,
            inert: true,
            now_s: Some(now),
            volumes: volumes::fake(now),
            fake_scans: vec![(
                "C:\\".into(),
                (u64::from(now) - 9 * 86_400) * 1000,
                612 << 30,
            )],
            ..Self::new()
        }
    }

    /// The series keys in recorder order (shots and tests).
    pub(crate) fn series_keys(&self) -> Vec<String> {
        self.series.iter().map(|r| r.key.clone()).collect()
    }

    /// Forget every point, as in the first second of a recording (a shot).
    pub(crate) fn clear_for_shot(&mut self) {
        self.series.clear();
    }

    /// True while a recorder thread exists. Never for `for_tests` and `fake`.
    pub(crate) fn is_recording(&self) -> bool {
        self.handle.is_some()
    }

    /// Unix seconds now, or the fixed time of the fake history.
    fn clock(&self) -> u32 {
        self.now_s.unwrap_or_else(recorder::unix_now)
    }

    /// A caller asked for one-second reads in the last two seconds.
    fn fast_wanted(&self) -> bool {
        self.fast_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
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
    /// Last 60 points of read + write, oldest first.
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
    /// Response of all disks, weighted by requests (as Disks › Activity shows it).
    pub resp_ms: Option<f32>,
    /// The numbers are old (the recorder stopped or is paused).
    pub stale: bool,
}

/// Once a frame: start the recorder, copy its rings, ask the gate for the one-second cadence.
pub(crate) fn tick(app: &mut SweepLoomApp, ctx: &egui::Context) {
    lifecycle::tick(app, ctx);
}

/// The Activity tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    view::ui(app, ui);
}

/// The platform has disk counters. The Mac App Store edition shows the tab once sysinfo has
/// reported I/O; everywhere else it is always there and says so when there is nothing to read.
pub(crate) fn available(app: &SweepLoomApp) -> bool {
    !crate::edition::STORE
        || app
            .disks
            .activity
            .series
            .iter()
            .any(|rings| !rings.fast.is_empty() || !rings.minute.is_empty())
}

/// The Activity tab is on screen: full process samples and the one-second cadence.
pub(crate) fn wants_live(app: &SweepLoomApp) -> bool {
    app.nav == Nav::Disks && app.disks.view == DisksView::Activity
}

/// The Disk modal's Activity tab wants one-second reads. Call it every frame the tab is visible: the
/// want lapses two seconds after the last call.
pub(crate) fn want_fast(app: &mut SweepLoomApp, on: bool) {
    app.disks.activity.fast_at = on.then(Instant::now);
}

/// Open the tab on a disk and a pane (the Health link, a spark click). Switching the tab itself is
/// the caller's job (`pick_tab`).
pub(crate) fn focus(app: &mut SweepLoomApp, disk: Option<&DiskId>, pane: Option<Pane>) {
    let act = &mut app.disks.activity;
    if let Some(id) = disk {
        let key = act
            .series
            .iter()
            .find(|r| r.key == id.unique || r.info.number == Some(id.number))
            .map_or_else(|| id.unique.clone(), |r| r.key.clone());
        act.ui.disk = Some(key);
    }
    if let Some(pane) = pane {
        act.ui.pane = pane;
        act.ui.tight = Tab::Pane(pane);
    }
}

/// A 64 x 18 spark of the last ten minutes in `rect`; a click opens the tab on that disk.
pub(crate) fn spark(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    app: &SweepLoomApp,
    disk: &DiskId,
) -> egui::Response {
    spark::draw(ui, rect, app, disk)
}

/// Every disk now, from the newest live point.
pub(crate) fn now(app: &SweepLoomApp) -> ActivityNow {
    api::now(app)
}

/// `(unix seconds, read bytes/s, write bytes/s)` over the last `secs` seconds of one disk, or the sum
/// of all disks when `disk` is `None`. Live points up to two minutes, minute points up to two days,
/// hour points beyond.
pub(crate) fn disk_series(
    app: &SweepLoomApp,
    disk: Option<&str>,
    secs: u32,
) -> Vec<(f64, Option<f32>, Option<f32>)> {
    api::disk_series(app, disk, secs)
}

/// Used and total bytes of the volume mounted at `mount` over `days` days, hourly.
pub(crate) fn volume_series(app: &SweepLoomApp, mount: &Path, days: u32) -> Vec<(f64, u64, u64)> {
    api::volume_series(app, mount, days)
}

/// Volumes were read: record at most one point per volume per hour, and one at once when a
/// volume's used bytes moved by more than 1 % of its size.
pub(crate) fn on_volumes(act: &mut Activity, found: &[(PathBuf, u64, u64)], now_ms: u64) {
    volumes::record(&mut act.volumes, act.store.as_ref(), found, now_ms);
}

/// Window closing: stop the recorder (it saves its rings), write the volumes, release the lock.
pub(crate) fn on_exit(app: &mut SweepLoomApp) {
    app.gate.stop();
    lifecycle::stop(&mut app.disks.activity);
}
