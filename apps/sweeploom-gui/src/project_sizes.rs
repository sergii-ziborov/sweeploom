//! Folder sizes measured in the background, one batch at a time, for the paths a caller names.
//!
//! The window names none: nothing measures on its own. The poll still drains a worker that
//! was started, records what it measured in the scan history and keeps recent sizes from being
//! measured again.

use std::collections::HashSet;
use std::path::PathBuf;

use crossbeam_channel::{Receiver, TryRecvError};
use sweeploom_storage::{DiskUsage, directory_disk_usage};

type Measured = (PathBuf, Result<DiskUsage, String>);

/// Saved sizes younger than this are not measured again.
const RECENT_MS: u64 = 12 * 60 * 60 * 1000;

#[derive(Default)]
pub(crate) struct ProjectSizes {
    /// Measured since launch.
    fresh: HashSet<PathBuf>,
    /// Saved sizes recent enough to skip.
    recent: HashSet<PathBuf>,
    worker: Option<Receiver<Measured>>,
}

impl ProjectSizes {
    pub(crate) fn restore(history: &crate::scan_history::ScanHistory) -> Self {
        let mut sizes = Self::default();
        let now = crate::scan_history::now_ms();
        for series in history
            .series()
            .iter()
            .filter(|series| series.source == crate::scan_history::Source::Projects)
        {
            if now.saturating_sub(series.latest().at) < RECENT_MS {
                sizes.recent.insert(series.path.clone());
            }
        }
        sizes
    }

    /// No measurement is running.
    #[cfg(test)]
    pub(crate) fn is_idle(&self) -> bool {
        self.worker.is_none()
    }

    /// Fold what the worker measured, then start a batch of `paths` not measured yet.
    pub(crate) fn poll(
        &mut self,
        paths: &[PathBuf],
        batch: usize,
        ctx: &eframe::egui::Context,
        history: &mut crate::scan_history::ScanHistory,
    ) {
        if let Some(rx) = &self.worker {
            loop {
                match rx.try_recv() {
                    Ok((path, usage)) => {
                        if let Ok(usage) = &usage {
                            history.record_batch(
                                crate::scan_history::Source::Projects,
                                vec![(path.clone(), *usage, basis())],
                                crate::scan_history::now_ms(),
                            );
                        }
                        self.fresh.insert(path);
                    }
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            self.worker = None;
        }
        let paths: Vec<_> = paths
            .iter()
            .filter(|path| !self.fresh.contains(*path) && !self.recent.contains(*path))
            .take(batch)
            .cloned()
            .collect();
        if paths.is_empty() {
            return;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        self.worker = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in paths {
                let usage = std::panic::catch_unwind(|| directory_disk_usage(&path))
                    .map_err(|_| "Directory measurement failed".to_owned())
                    .and_then(|result| result.map_err(|error| error.to_string()));
                if tx.send((path, usage)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
}

fn basis() -> crate::scan_history::Basis {
    if cfg!(unix) {
        crate::scan_history::Basis::Allocated
    } else {
        crate::scan_history::Basis::Logical
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(name: &str) -> crate::scan_history::ScanHistory {
        crate::scan_history::ScanHistory::load(std::env::temp_dir().join(format!(
            "sweeploom-sizes-{name}-{}.json",
            std::process::id()
        )))
    }

    #[test]
    fn polling_no_paths_drains_a_finished_worker_and_records_its_sizes() {
        let path = PathBuf::from("/project");
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut sizes = ProjectSizes {
            worker: Some(rx),
            ..Default::default()
        };
        let usage = DiskUsage {
            bytes: 4096,
            complete: true,
            ..Default::default()
        };
        tx.send((path.clone(), Ok(usage))).unwrap();
        drop(tx);
        let mut history = history("drain");
        sizes.poll(&[], 8, &eframe::egui::Context::default(), &mut history);
        assert!(sizes.is_idle(), "the worker is done and none was started");
        let series = history
            .get(crate::scan_history::Source::Projects, &path)
            .expect("the measurement was recorded");
        assert_eq!(series.latest().usage.bytes, 4096);
        assert!(sizes.fresh.contains(&path));
    }

    #[test]
    fn no_path_means_no_walk() {
        let mut sizes = ProjectSizes::default();
        let mut history = history("none");
        sizes.poll(&[], 8, &eframe::egui::Context::default(), &mut history);
        assert!(sizes.is_idle());
    }
}
