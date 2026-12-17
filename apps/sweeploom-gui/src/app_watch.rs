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

/// Hidden in the tray with In the tray = Keep, the timeline takes its own
/// sample this often (the worker's `TRAY_CADENCE`).
pub(crate) const TRAY_EVERY: Duration = Duration::from_secs(30);

/// Watch runs in the tray: it is on, may run in the background, and is live.
#[must_use]
pub(crate) fn watch_runs_in_tray(prefs: &Prefs, watch_inert: bool) -> bool {
    !watch_inert && prefs.watch_live && prefs.watch_background
}

/// Time until the timeline's own tray sample is due. Zero when it is.
#[must_use]
pub(crate) fn tray_wait(last: Option<Instant>, now: Instant) -> Duration {
    last.map_or(Duration::ZERO, |last| {
        TRAY_EVERY.saturating_sub(now.saturating_duration_since(last))
    })
}

/// A tray sample for the timeline alone is due: the timeline keeps recording in
/// the tray (Keep), Watch does not already sample there, and 30 s passed since
/// the last such sample. With Watch in the background, `background_due` rules
/// and nothing changes.
#[must_use]
pub(crate) fn tray_due(
    prefs: &Prefs,
    watch_inert: bool,
    last: Option<Instant>,
    now: Instant,
) -> bool {
    prefs.rewind.records_in_tray()
        && !watch_runs_in_tray(prefs, watch_inert)
        && tray_wait(last, now).is_zero()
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
#[cfg(test)]
pub(crate) use crate::app_tray_parts::watch_text as tray_text;

impl SweepLoomApp {
    /// Hidden in the tray: Watch runs only when `watch_background` is on. With
    /// In the tray = Keep the timeline samples the tray on its own, and Watch
    /// does not read those samples. Returns the deep-idle repaint interval.
    pub(crate) fn watch_in_background(&mut self, ctx: &egui::Context) -> Duration {
        if !watch_runs_in_tray(&self.prefs, self.watch.is_inert()) {
            return self.tray_timeline_sample(ctx);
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
        if self.tray.is_some()
            && let Some(n) = self.watch.tray_changed()
            && (n > 0 || !self.prefs.tray_meter)
        {
            self.tray_parts.set_watch_new(n);
            crate::app_tray::publish(self);
        }
        BACKGROUND_EVERY
    }

    /// The timeline's own sample in the tray (Keep, Watch not in the
    /// background). Returns when to wake next: never later than `TRAY_EVERY`.
    /// A sample the worker cannot take (not started yet after an autostart to
    /// the tray, or the machine is locked) would be thrown away, so none is
    /// taken and the slow clock runs.
    fn tray_timeline_sample(&mut self, ctx: &egui::Context) -> Duration {
        if !self.prefs.rewind.records_in_tray() || !self.rewind.can_record() {
            return Duration::from_secs(60);
        }
        let now = Instant::now();
        if self.live_rx.is_none()
            && tray_due(
                &self.prefs,
                self.watch.is_inert(),
                self.last_tray_sample,
                now,
            )
        {
            self.spawn_live(ctx, SampleKind::Background);
            if self.live_rx.is_some() {
                self.last_tray_sample = Some(now);
            }
        }
        tray_wait(self.last_tray_sample, now).clamp(Duration::from_secs(1), TRAY_EVERY)
    }
}

#[cfg(test)]
#[path = "app_watch_tests.rs"]
mod tests;
