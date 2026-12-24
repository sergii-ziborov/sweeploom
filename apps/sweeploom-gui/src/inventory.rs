//! Bounded, on-demand background snapshots for the Workspace inventory screens.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError};
use eframe::egui;

static NEXT_WORKER: AtomicUsize = AtomicUsize::new(1);

struct Stored<T> {
    value: T,
    at: Instant,
}

/// The last good report stays visible while a replacement is being read.
pub(crate) struct InventoryCache<T> {
    stored: Option<Stored<T>>,
    pending: Option<Receiver<T>>,
    dirty: bool,
}

impl<T> Default for InventoryCache<T> {
    fn default() -> Self {
        Self {
            stored: None,
            pending: None,
            dirty: true,
        }
    }
}

impl<T: Send + 'static> InventoryCache<T> {
    /// Return the last completed report, if any.
    pub(crate) fn latest(&self) -> Option<&T> {
        self.stored.as_ref().map(|stored| &stored.value)
    }

    /// Keep the current rows and request a fresh report on the next `want`.
    pub(crate) fn refresh(&mut self) {
        self.dirty = true;
    }

    /// Apply a finished report and clear a disconnected worker.
    pub(crate) fn take_finished(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(value) => {
                self.stored = Some(Stored {
                    value,
                    at: Instant::now(),
                });
                self.pending = None;
                self.dirty = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
            }
        }
    }

    /// Start at most one worker, only when the caller's visible screen asks.
    pub(crate) fn want(
        &mut self,
        ctx: &egui::Context,
        freshness: Duration,
        load: fn() -> T,
    ) -> Duration {
        self.take_finished();
        let stale = self
            .stored
            .as_ref()
            .is_none_or(|stored| stored.at.elapsed() >= freshness);
        if (self.dirty || stale) && self.pending.is_none() {
            let (tx, rx) = crossbeam_channel::bounded(1);
            let id = NEXT_WORKER.fetch_add(1, Ordering::Relaxed);
            let spawn = std::thread::Builder::new()
                .name(format!("sweeploom-inventory-{id}"))
                .spawn(move || {
                    let _ = tx.send(load());
                });
            match spawn {
                Ok(_) => {
                    self.pending = Some(rx);
                    self.dirty = false;
                }
                Err(_) => self.dirty = true,
            }
        }
        let wait = if self.pending.is_some() {
            Duration::from_millis(100)
        } else {
            self.stored.as_ref().map_or(freshness, |stored| {
                freshness.saturating_sub(stored.at.elapsed())
            })
        };
        ctx.request_repaint_after(wait);
        wait
    }

    /// Pin a completed report in tests and screenshot tours, without OS I/O.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn seed(&mut self, value: T) {
        self.stored = Some(Stored {
            value,
            at: Instant::now(),
        });
        self.pending = None;
        self.dirty = false;
    }

    #[cfg(test)]
    pub(crate) fn pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
