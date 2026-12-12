//! Git dirty check for session projects, off the UI thread and cached.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui;

const FRESH: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Entry {
    at: Instant,
    blocked: Option<bool>,
    running: bool,
}

static CACHE: Mutex<Option<HashMap<PathBuf, Entry>>> = Mutex::new(None);

/// Last known "has Git changes" for `project`. `None` until the first check lands.
/// A stale or missing entry starts one background inspect; the frame never blocks.
pub fn blocked(ctx: &egui::Context, project: &Path) -> Option<bool> {
    blocked_with(ctx, project, crate::rewind::spawns_held())
}

/// `blocked`, with `held` true while the timeline shows a past moment: the
/// cached answer only, and no inspect is started for a project of the past (D9).
pub(crate) fn blocked_with(ctx: &egui::Context, project: &Path, held: bool) -> Option<bool> {
    let mut guard = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let cache = guard.get_or_insert_with(HashMap::new);
    let entry = cache.get(project).copied();
    let stale = !held && entry.is_none_or(|e| !e.running && e.at.elapsed() >= FRESH);
    if stale {
        cache.insert(
            project.to_owned(),
            Entry {
                at: Instant::now(),
                blocked: entry.and_then(|e| e.blocked),
                running: true,
            },
        );
        let path = project.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let blocked = sweeploom_dev::inspect(&path).assessment().is_blocked();
            let mut guard = CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.get_or_insert_with(HashMap::new).insert(
                path,
                Entry {
                    at: Instant::now(),
                    blocked: Some(blocked),
                    running: false,
                },
            );
            ctx.request_repaint();
        });
    }
    entry.and_then(|e| e.blocked)
}

/// True when a check was ever started for `project`.
#[cfg(test)]
pub(crate) fn tracked(project: &Path) -> bool {
    CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|cache| cache.contains_key(project))
}
