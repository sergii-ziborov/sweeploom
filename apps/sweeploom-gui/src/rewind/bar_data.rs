//! What the bar reads from the worker's published state, and its cache.
//!
//! The UI only `try_lock`s the shared state and clones chunk pointers. The
//! bins are rebuilt once per recorded sample, per width and per window, and
//! kept in egui's temp storage in between.

use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui;
use sweeploom_rewind::{Event, SparkPoint, Stats, unix_ms};

use super::binning::{Bins, Key, bins};
use crate::app::SweepLoomApp;

/// The small facts of the published state.
#[derive(Clone)]
pub(super) struct Meta {
    /// Oldest frame kept, unix ms.
    pub oldest: Option<u64>,
    /// Newest frame recorded, unix ms.
    pub newest: Option<u64>,
    /// Frames from here on are kept as sampled.
    pub fast_from: Option<u64>,
    /// Set when the memory cap dropped older frames.
    pub cut_by_cap: Option<u64>,
    /// Set after an internal error.
    pub error: Option<String>,
    /// Counters.
    pub stats: Stats,
}

/// One consistent copy of the published state and the bins made from it.
pub(super) struct Data {
    pub key: Key,
    spark: Vec<Arc<[SparkPoint]>>,
    events: Vec<Arc<[Event]>>,
    pub meta: Meta,
    /// The bins for `key`.
    pub bins: Bins,
}

fn cache_id() -> egui::Id {
    egui::Id::new("rewind-bar-data")
}

fn ms(time: Option<SystemTime>) -> Option<u64> {
    time.map(unix_ms)
}

fn build(
    key: Key,
    spark: Vec<Arc<[SparkPoint]>>,
    events: Vec<Arc<[Event]>>,
    meta: Meta,
    t1: u64,
) -> Data {
    let window_start = t1.saturating_sub(key.window_ms);
    let start = meta.oldest.unwrap_or(window_start).max(window_start);
    let span = (start.min(t1.saturating_sub(1)), t1);
    Data {
        key,
        bins: bins(&spark, &events, span, key.width),
        spark,
        events,
        meta,
    }
}

/// The state for a track `width` pixels wide. Reuses the last copy while the
/// worker holds the lock, and while nothing changed.
pub(super) fn data(ctx: &egui::Context, app: &SweepLoomApp, width: usize) -> Option<Arc<Data>> {
    let window_ms = app.prefs.rewind.duration().as_millis() as u64;
    let last: Option<Arc<Data>> = ctx.data(|data| data.get_temp(cache_id()));
    let shared = app.rewind.handle.as_ref()?.shared();
    let fresh = match shared.try_lock() {
        Ok(shared) => {
            let key = Key {
                generation: shared.generation,
                width,
                window_ms,
            };
            if let Some(last) = last.filter(|last| last.key == key) {
                return Some(last);
            }
            let meta = Meta {
                oldest: ms(shared.oldest),
                newest: ms(shared.newest),
                fast_from: ms(shared.fast_from),
                cut_by_cap: ms(shared.cut_by_cap),
                error: shared.error.clone(),
                stats: shared.stats,
            };
            let t1 = meta.newest.unwrap_or_else(|| unix_ms(SystemTime::now()));
            build(key, shared.spark.clone(), shared.events.clone(), meta, t1)
        }
        // The worker is publishing: keep last frame's copy, re-binned if the
        // track changed size meanwhile.
        Err(_) => {
            let last = last?;
            if last.key.width == width && last.key.window_ms == window_ms {
                return Some(last);
            }
            let key = Key {
                width,
                window_ms,
                ..last.key
            };
            let t1 = last.bins.t1;
            build(
                key,
                last.spark.clone(),
                last.events.clone(),
                last.meta.clone(),
                t1,
            )
        }
    };
    let fresh = Arc::new(fresh);
    ctx.data_mut(|data| data.insert_temp(cache_id(), fresh.clone()));
    Some(fresh)
}
