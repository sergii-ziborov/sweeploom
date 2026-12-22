//! Counters every walk worker updates without the queue lock.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::node::InventoryLimits;

/// Most unreadable folders a report lists.
const MAX_UNREAD: usize = 200;

/// Counters every worker updates without the queue lock.
pub(super) struct Shared {
    pub limits: InventoryLimits,
    entries: AtomicU64,
    capped: AtomicBool,
    stopped: AtomicBool,
    hint: Mutex<String>,
    unread: Mutex<Vec<PathBuf>>,
}

impl Shared {
    pub fn new(limits: InventoryLimits) -> Self {
        Self {
            limits,
            entries: AtomicU64::new(0),
            capped: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            hint: Mutex::new(String::new()),
            unread: Mutex::new(Vec::new()),
        }
    }

    /// Count one entry. `false` once this entry reaches the cap.
    pub(super) fn count(&self) -> bool {
        let seen = self.entries.fetch_add(1, Ordering::Relaxed) + 1;
        if self.limits.max_entries.is_some_and(|max| seen >= max) {
            self.capped.store(true, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub(super) fn add_entries(&self, count: u64) {
        self.entries.fetch_add(count, Ordering::Relaxed);
    }

    pub fn entries(&self) -> u64 {
        self.entries.load(Ordering::Relaxed)
    }

    pub fn capped(&self) -> bool {
        self.capped.load(Ordering::Relaxed)
    }

    pub(super) fn set_hint(&self, path: &Path) {
        if let (Ok(mut hint), Some(name)) = (self.hint.try_lock(), path.file_name()) {
            *hint = name.to_string_lossy().into_owned();
        }
    }

    pub fn hint(&self) -> String {
        self.hint
            .lock()
            .map(|hint| hint.clone())
            .unwrap_or_default()
    }

    /// Ask every worker to stop: like the entry cap, but the caller discards the result.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.capped.store(true, Ordering::Relaxed);
    }

    /// True once [`Shared::stop`] ran.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Remember a folder that could not be listed. Only outermost paths, at most [`MAX_UNREAD`].
    pub fn note_unread(&self, dir: &Path) {
        let mut unread = self.unread.lock().unwrap_or_else(|err| err.into_inner());
        record_unread(&mut unread, dir);
    }

    /// The unreadable folders recorded so far, path order.
    pub fn take_unread(&self) -> Vec<PathBuf> {
        let mut unread = self.unread.lock().unwrap_or_else(|err| err.into_inner());
        let mut taken = std::mem::take(&mut *unread);
        taken.sort();
        taken
    }
}

/// Append `dir` to `list` unless a listed folder already contains it or the list is full.
pub(super) fn record_unread(list: &mut Vec<PathBuf>, dir: &Path) {
    if list.len() >= MAX_UNREAD || list.iter().any(|seen| dir.starts_with(seen)) {
        return;
    }
    list.push(dir.to_path_buf());
}
