//! Live free-space readings for the Overview Disk card and the Cleanup volume picker.
//!
//! `app.volumes` used to be read once at startup, so a copied file or an emptied
//! bin never showed. A refresh runs on a worker thread because `volume_space()` can
//! block on an unreachable network drive. A read that takes longer than
//! [`ABANDON_AFTER`] is abandoned (the thread finishes on its own and its result is
//! dropped) and the next one waits [`COOLDOWN`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError};
use eframe::egui;

use crate::app::SweepLoomApp;

/// Mount point, total bytes, available bytes.
pub(crate) type Volumes = Vec<(PathBuf, u64, u64)>;

type Reader = Arc<dyn Fn() -> Volumes + Send + Sync>;

/// How often a visible window reads the volumes.
pub(crate) const VISIBLE_EVERY: Duration = Duration::from_secs(5);
/// A read slower than this is dropped.
pub(crate) const ABANDON_AFTER: Duration = Duration::from_secs(5);
/// Pause after an abandoned read, so a dead drive costs one thread a minute.
pub(crate) const COOLDOWN: Duration = Duration::from_secs(60);

struct Inflight {
    rx: Receiver<Volumes>,
    since: Instant,
}

/// Timer and worker for the volume list.
pub(crate) struct VolumesLive {
    /// `None` for an inert instance: it never spawns.
    reader: Option<Reader>,
    inflight: Option<Inflight>,
    last_start: Option<Instant>,
    cooldown_until: Option<Instant>,
    forced: bool,
    updated_at: Option<Instant>,
}

impl VolumesLive {
    /// Reads the real volumes.
    pub(crate) fn new() -> Self {
        Self::with_reader(Arc::new(sweeploom_process::volume_space))
    }

    /// Never reads: for tests that draw screens and must not spawn threads.
    #[cfg(test)]
    pub(crate) fn inert() -> Self {
        Self {
            reader: None,
            ..Self::with_reader(Arc::new(Vec::new))
        }
    }

    fn with_reader(reader: Reader) -> Self {
        Self {
            reader: Some(reader),
            inflight: None,
            last_start: None,
            cooldown_until: None,
            forced: false,
            updated_at: None,
        }
    }

    /// Read again at the next poll, whatever the interval says (window shown, Refresh).
    pub(crate) fn force(&mut self) {
        self.forced = true;
    }

    /// When the last read finished.
    #[allow(dead_code)]
    pub(crate) fn updated_at(&self) -> Option<Instant> {
        self.updated_at
    }

    /// Take a finished read and start the next one when it is due. `every` is the
    /// wanted interval, `None` while nothing is on screen. Returns the volumes of a
    /// read that finished since the last poll.
    pub(crate) fn poll(
        &mut self,
        ctx: &egui::Context,
        every: Option<Duration>,
        now: Instant,
    ) -> Option<Volumes> {
        let done = self.take_finished(now);
        if let Some(every) = every
            && self.inflight.is_none()
            && self.due(every, now)
        {
            self.start(ctx, now);
        }
        done
    }

    fn take_finished(&mut self, now: Instant) -> Option<Volumes> {
        let inflight = self.inflight.as_ref()?;
        match inflight.rx.try_recv() {
            Ok(volumes) => {
                self.inflight = None;
                self.updated_at = Some(now);
                Some(volumes)
            }
            Err(TryRecvError::Empty)
                if now.saturating_duration_since(inflight.since) > ABANDON_AFTER =>
            {
                self.inflight = None;
                self.cooldown_until = Some(now + COOLDOWN);
                None
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.inflight = None;
                self.cooldown_until = Some(now + COOLDOWN);
                None
            }
        }
    }

    fn due(&self, every: Duration, now: Instant) -> bool {
        if self.reader.is_none() {
            return false;
        }
        if self.cooldown_until.is_some_and(|until| now < until) {
            return false;
        }
        self.forced
            || self
                .last_start
                .is_none_or(|at| now.saturating_duration_since(at) >= every)
    }

    fn start(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(reader) = self.reader.clone() else {
            return;
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("sweeploom-volumes".into())
            .spawn(move || {
                let _ = tx.send(reader());
                ctx.request_repaint();
            });
        // The attempt counts even when the spawn failed: the next try waits a full interval.
        self.last_start = Some(now);
        self.forced = false;
        if spawned.is_ok() {
            self.inflight = Some(Inflight { rx, since: now });
        }
    }
}

impl SweepLoomApp {
    /// Fold a finished volume read into `volumes`; start the next one when due.
    /// Visible window: every [`VISIBLE_EVERY`]. Minimized or hidden to the tray:
    /// nothing starts, so tray deep idle stays free of disk reads.
    pub(crate) fn poll_volumes(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|input| input.viewport().minimized) == Some(true);
        let every = (!self.hidden && !minimized).then_some(VISIBLE_EVERY);
        if let Some(fresh) = self.volumes_live.poll(ctx, every, Instant::now())
            && fresh != self.volumes
        {
            self.volumes = fresh;
        }
    }
}

#[cfg(test)]
#[path = "volumes_live_tests.rs"]
mod tests;
