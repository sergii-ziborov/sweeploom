//! What the rest of the app may ask of the timeline besides the read API:
//! the numbers the Settings pane shows, a restart after an internal error,
//! and (debug builds) tray marks for the shot tour.
//!
//! They are methods on the app so no other module needs to see the worker.

use std::time::Duration;

use sweeploom_rewind::Control;

use crate::app::SweepLoomApp;

/// Memory and span of the timeline, as Settings words them.
pub(crate) struct Usage {
    /// Bytes of the store.
    pub bytes: usize,
    /// Bytes that exist only while paused.
    pub transient: usize,
    /// How far back the oldest frame is from the newest.
    pub kept: Duration,
    /// The worker records every other sample to keep up.
    pub thinned: bool,
    /// The worker stopped after an internal error.
    pub error: bool,
}

impl SweepLoomApp {
    /// The worker's counters. `None` while no worker runs or it is publishing.
    pub(crate) fn timeline_usage(&self) -> Option<Usage> {
        let shared = self.rewind.handle.as_ref()?.shared();
        let shared = shared.try_lock().ok()?;
        let kept = shared
            .oldest
            .zip(shared.newest)
            .and_then(|(oldest, newest)| newest.duration_since(oldest).ok())
            .unwrap_or_default();
        Some(Usage {
            bytes: shared.stats.bytes,
            transient: shared.stats.transient_bytes,
            kept,
            thinned: shared.stats.thinned,
            error: shared.error.is_some(),
        })
    }

    /// Start recording again after an internal error.
    pub(crate) fn timeline_restart(&mut self) {
        if let Some(handle) = &self.rewind.handle {
            handle.send(Control::Restart);
        }
    }

    /// Debug shots: show the hover card as if the pointer rested at `frac` of
    /// the track (`None` stops).
    #[cfg(debug_assertions)]
    pub(crate) fn timeline_force_hover(&self, ctx: &eframe::egui::Context, frac: Option<f32>) {
        super::force_hover(ctx, frac);
    }

    /// Debug shots: record that the window sat in the tray from `from` to `to`.
    #[cfg(debug_assertions)]
    pub(crate) fn timeline_mark_tray(
        &mut self,
        (from, to): (std::time::SystemTime, std::time::SystemTime),
    ) {
        if let Some(handle) = &self.rewind.handle {
            handle.send(Control::Tray {
                at: from,
                hidden: true,
            });
            handle.send(Control::Tray {
                at: to,
                hidden: false,
            });
        }
    }
}
