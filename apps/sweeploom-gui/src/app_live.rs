//! Background/foreground transitions, live sampling and deep-link routing.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};
use sweeploom_history::HistoryStore;
use sweeploom_network::enrich_network;
use sweeploom_process::{ProcessSampler, ProcessSnapshotSet};

use super::SweepLoomApp;
use crate::tray;
use crate::watch::SampleKind;

#[path = "app_install.rs"]
mod install;
#[cfg(test)]
#[path = "app_live_tests.rs"]
mod tests;
#[path = "app_watch.rs"]
mod watch_sample;

impl SweepLoomApp {
    pub(crate) fn observation_gap(&self) -> bool {
        self.observation.has_gap()
    }

    pub(crate) fn persist_prefs(&self) {
        self.prefs
            .save(&self.locations.app_config.join("prefs.json"));
    }

    /// An older vault copy on a drive was just rewritten without its Windows Hello data: queue the
    /// one-time "rotate the vault key" card. Once the card was answered it never returns.
    pub(crate) fn offer_key_rotation(&mut self) {
        if self.prefs.vault.rotate_offer == crate::prefs::RotateOffer::Idle {
            self.prefs.vault.rotate_offer = crate::prefs::RotateOffer::Pending;
            self.persist_prefs();
        }
    }

    pub(crate) fn sync_tray(&mut self) {
        if self.prefs.tray_enabled && tray::is_supported() {
            if self.tray.is_none() {
                self.tray = tray::create();
            }
        } else {
            self.tray = None;
        }
    }

    pub(crate) fn leave_background(&mut self, ctx: &egui::Context) {
        // Settings calls this too, with the window already on screen: no
        // "Window is back" mark then.
        if std::mem::replace(&mut self.hidden, false) {
            crate::rewind::on_shown(self);
        }
        self.gate.set_hidden(false);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1360.0, 860.0)));
        // Visible(false) stops Windows redraws, so restore both flags.
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
        self.volumes_live.force();
        self.refresh_now();
    }

    pub(crate) fn enter_background(&mut self, ctx: &egui::Context) {
        // First, so a paused timeline is live again before the live state is dropped.
        crate::rewind::on_hidden(self);
        self.hidden = true;
        self.gate.set_hidden(true);
        self.hid_at = Instant::now();
        self.history = HistoryStore::default();
        // Disk results (AI stores, Review, Projects, Explorer) survive the tray;
        // only live process state is dropped.
        self.inspect.close();
        self.net.ui.node = None;
        self.watch.flush();
        self.snapshot = None;
        self.sessions.clear();
        self.planned_keys.clear();
        self.selected_session = None;
        self.pending_stop = None;
        self.observation.mark_gap();
        if let Some(sampler) = &mut self.sampler {
            sampler.enter_quiet();
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        // Keep the window visible to winit so tray clicks still wake a frame.
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        ctx.request_repaint();
        sweeploom_autofill::trim_memory();
    }

    pub(crate) fn refresh_live(&mut self, ctx: &egui::Context) {
        self.watch.sync_prefs(&self.prefs);
        if self.poll_live(ctx) {
            return;
        }
        // Cleanup, Explorer, AI, and Settings do not paint the process table.
        // Regrouping every sample there kept a core busy on the UI thread, so
        // those screens take only Watch's light sample.
        let full = self.nav.needs_live_sample()
            || self.inspect.wants_live()
            || self.vitals.wants_live()
            || crate::disks::activity::wants_live(self);
        let since_light = self.watch.last_light().map(|at| at.elapsed());
        let plan = watch_sample::sample_plan(
            &self.prefs,
            full,
            self.watch.wants_live(&self.prefs),
            self.last_sample.elapsed(),
            since_light,
        );
        if let Some(kind) = plan {
            self.spawn_live(ctx, kind);
        }
    }
    /// Take a finished sample. True while one is still running or waiting out a scroll.
    pub(crate) fn poll_live(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.live_rx else {
            return false;
        };
        // A scroll frame must not fold the process table. The gesture already repaints.
        let scrolling = !self.hidden && ctx.input(|input| input.time_since_last_scroll() < 0.35);
        if scrolling {
            ctx.request_repaint_after(Duration::from_millis(400));
            return true;
        }
        let Ok(fetch) = rx.try_recv() else {
            return true;
        };
        self.live_rx = None;
        // Live writers always see live state, even while the screens show a past moment.
        self.with_live(|app| app.finish_live(fetch));
        false
    }

    pub(crate) fn spawn_live(&mut self, ctx: &egui::Context, kind: SampleKind) {
        let Some(sampler) = self.sampler.take() else {
            return;
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.live_rx = Some(rx);
        let offer = self.rewind.tap(&self.prefs.rewind, !self.hidden);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("sweeploom-live".into())
            .spawn(move || {
                let fetch = sample_off_ui(sampler, kind, &offer);
                let _ = tx.send(fetch);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.live_rx = None;
            self.sampler = Some(ProcessSampler::new());
        }
    }

    fn finish_live(&mut self, fetch: LiveFetch) {
        self.sampler = Some(fetch.sampler);
        if self.rewind.is_fake() {
            // A made-up timeline stands in: real samples go nowhere.
            self.last_sample = Instant::now();
            return;
        }
        // Only Watch's own background path feeds Watch; a tray sample taken for
        // the timeline alone (Keep with Watch in background off) is not read.
        let background =
            self.prefs.watch_live && self.prefs.watch_background && !self.watch.is_inert();
        let (kind, at) = (fetch.kind, fetch.snapshot.as_ref().map(|s| s.captured_at));
        match (fetch.kind, fetch.snapshot) {
            (SampleKind::Full, Some(snapshot)) if !self.hidden => self.install_snapshot(snapshot),
            (SampleKind::Full, None) if !self.hidden => self.last_sample = Instant::now(),
            (kind, Some(snapshot)) if kind != SampleKind::Full && (!self.hidden || background) => {
                watch_sample::light(self, snapshot, kind);
            }
            // A failed light sample still waits out its interval.
            (kind, None) if kind != SampleKind::Full && (!self.hidden || background) => {
                self.watch.note_light(Instant::now());
            }
            _ => {}
        }
        if self.hidden
            && let Some(sampler) = &mut self.sampler
        {
            sampler.enter_quiet();
        }
        crate::rewind::after_sample(self, &kind, at);
    }

    /// Redraw cadence. A running scan stays at 200 ms so progress moves;
    /// that does not shorten the process-sample interval above.
    pub(crate) fn frame_interval(&self) -> Duration {
        if self.scanning
            || self.ai_listing
            || self.scan_rx.is_some()
            || self.apply_rx.is_some()
            || self.scan_history.has_pending()
        {
            Duration::from_millis(200)
        } else {
            self.prefs.power.repaint_interval()
        }
    }

    /// Folders to measure this frame.
    ///
    /// On Projects, largest generated output goes first. Elsewhere only High
    /// keeps walking, and only the discovered roots.
    pub(crate) fn measure_paths(&self) -> Vec<PathBuf> {
        let on_projects =
            self.native_cleanup.shows_projects() && self.nav == crate::nav::Nav::Cleanup;
        if self.prefs.power.measures_on_projects_only() && !on_projects {
            return Vec::new();
        }
        if on_projects && !self.project_cards.is_empty() {
            let mut cards: Vec<_> = self.project_cards.iter().collect();
            cards.sort_by_key(|card| std::cmp::Reverse(card.artifact_bytes));
            return cards.into_iter().map(|card| card.path.clone()).collect();
        }
        self.project_roots.clone()
    }

    pub(crate) fn refresh_now(&mut self) {
        let Some(sampler) = &mut self.sampler else {
            return;
        };
        if self.rewind.is_fake() {
            return;
        }
        let mut snapshot = sampler.refresh(Duration::ZERO);
        snapshot.resolve_parents();
        let _ = enrich_network(&mut snapshot.processes);
        let at = snapshot.captured_at;
        self.rewind
            .tap(&self.prefs.rewind, !self.hidden)
            .send(&snapshot, SampleKind::Full);
        self.with_live(|app| {
            app.install_snapshot(snapshot);
            crate::rewind::after_sample(app, &SampleKind::Full, Some(at));
        });
    }
}

/// Process sample finished away from the UI thread.
pub(crate) struct LiveFetch {
    sampler: ProcessSampler,
    snapshot: Option<ProcessSnapshotSet>,
    kind: SampleKind,
}

/// `sysinfo` and the socket walk block for a noticeable slice of a second.
fn sample_off_ui(
    mut sampler: ProcessSampler,
    kind: SampleKind,
    offer: &crate::rewind::Offer,
) -> LiveFetch {
    let snapshot = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let mut snapshot = sampler.refresh(Duration::ZERO);
        snapshot.resolve_parents();
        let _ = enrich_network(&mut snapshot.processes);
        // The timeline records exactly the samples SweepLoom already takes.
        offer.send(&snapshot, kind);
        snapshot
    }));
    LiveFetch {
        sampler,
        snapshot: snapshot.ok(),
        kind,
    }
}
