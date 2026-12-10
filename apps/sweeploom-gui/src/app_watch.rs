//! Watch sampling (spec W.2, W.7): which sample to take, light samples on
//! screens that do not sample, and the opt-in background path.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::prefs::Prefs;
use crate::watch::{SampleInfo, SampleKind, TickGate, Watch};

/// Background light samples come this often.
pub(crate) const BACKGROUND_EVERY: Duration = Duration::from_secs(30);

/// Which sample `refresh_live` takes now, if any.
///
/// A live screen (or the Inspector) takes the full sample at the power
/// interval, and Watch reads it. Elsewhere Watch asks for a light sample
/// every `Watch::interval`. `since_full` and `since_light` are the times
/// since the last sample of each kind.
#[must_use]
pub(crate) fn sample_plan(
    prefs: &Prefs,
    full_wanted: bool,
    watch_wants: bool,
    since_full: Duration,
    since_light: Option<Duration>,
) -> Option<SampleKind> {
    if full_wanted {
        return (since_full >= prefs.power.sample_interval()).then_some(SampleKind::Full);
    }
    let interval = Watch::interval(prefs);
    let due = since_light.is_none_or(|gap| gap >= interval) && since_full >= interval;
    (watch_wants && due).then_some(SampleKind::WatchOnly)
}

/// A background light sample is due: Watch is on, it may run in the
/// background, and 30 s passed since the last light sample.
#[must_use]
pub(crate) fn background_due(prefs: &Prefs, last: Option<Instant>, now: Instant) -> bool {
    prefs.watch_live
        && prefs.watch_background
        && last.is_none_or(|last| now.duration_since(last) >= BACKGROUND_EVERY)
}

/// The nominal gap of a sample kind.
#[must_use]
pub(crate) fn cadence(prefs: &Prefs, kind: SampleKind) -> Duration {
    match kind {
        SampleKind::Full => prefs.power.sample_interval(),
        SampleKind::WatchOnly => Watch::interval(prefs),
        SampleKind::Background => BACKGROUND_EVERY,
    }
}

/// The light path: flows and Watch only. No history, no rescore, no session
/// regrouping; the snapshot is dropped and `last_sample` is left alone.
pub(crate) fn light(app: &mut SweepLoomApp, snapshot: ProcessSnapshotSet, kind: SampleKind) {
    app.net.ingest(&snapshot);
    let info = SampleInfo {
        bytes: app.net.flows.bytes_available(),
        cadence: cadence(&app.prefs, kind),
        kind,
    };
    app.watch
        .on_sample(&snapshot, &app.net.flows, snapshot.captured_at, info);
    app.watch.note_light(Instant::now());
}

/// Tray tooltip text for `n` new Medium and High alerts.
#[must_use]
pub(crate) fn tray_text(n: usize) -> String {
    match n {
        0 => "SweepLoom".to_owned(),
        1 => "SweepLoom: 1 new Watch alert".to_owned(),
        n => format!("SweepLoom: {n} new Watch alerts"),
    }
}

impl SweepLoomApp {
    /// Hidden in the tray: Watch runs only when `watch_background` is on.
    /// Returns the deep-idle repaint interval.
    pub(crate) fn watch_in_background(&mut self, ctx: &egui::Context) -> Duration {
        if self.watch.is_inert() || !(self.prefs.watch_live && self.prefs.watch_background) {
            return Duration::from_secs(60);
        }
        if self.live_rx.is_none()
            && background_due(&self.prefs, self.watch.last_light(), Instant::now())
        {
            self.spawn_live(ctx, SampleKind::Background);
        }
        let gate = TickGate {
            visible: false,
            focused: false,
            inspector_open: false,
        };
        self.watch.tick(None, SystemTime::now(), gate);
        if let (Some(handle), Some(n)) = (&self.tray, self.watch.tray_changed())
            && (n > 0 || !self.prefs.tray_meter)
        {
            crate::tray::set_tooltip(handle, &tray_text(n));
        }
        BACKGROUND_EVERY
    }
}

#[cfg(test)]
#[path = "app_watch_tests.rs"]
mod tests;
