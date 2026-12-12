//! The ring files of Activity in `app_data/metrics/`: load, save, prune and the instance lock.
//!
//! One minute ring and one hour ring per disk (`disk-<hash>.m.ring`, `.h.ring`) and one hour ring
//! per volume (`vol-<hash>.h.ring`). A second SweepLoom instance finds `.lock` held by a live process
//! and records in memory only, so two instances never write the same rings. No process name, path
//! other than a volume mount, or address is stored.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sweeploom_disks::activity::{DiskPoint, VolumePoint};
use sweeploom_history::ringfile::{self, Ring, series_file};
use sweeploom_history::tiered::Tiered;

/// Series not written for this long are deleted at start.
const KEEP: Duration = Duration::from_secs(30 * 86_400);
/// Most disk series kept.
pub(super) const MAX_DISKS: usize = 16;
/// Most volume series kept.
pub(super) const MAX_VOLUMES: usize = 32;
/// Hour points of a volume: 90 days.
pub(super) const VOLUME_CAP: usize = 2160;

/// The metrics folder, and whether this instance may write to it.
#[derive(Clone)]
pub(super) struct Store {
    dir: PathBuf,
    memory_only: bool,
}

impl Store {
    /// Open `dir` (created if needed) and take the lock. `alive` says whether a process id still
    /// runs; a lock held by a live process, or a folder that cannot be made, means memory only.
    pub(super) fn open(dir: PathBuf, own_pid: u32, alive: &dyn Fn(u32) -> bool) -> Self {
        let memory_only = fs::create_dir_all(&dir).is_err() || !take_lock(&dir, own_pid, alive);
        Self { dir, memory_only }
    }

    /// A store that never touches the disk.
    pub(super) fn memory(dir: PathBuf) -> Self {
        Self {
            dir,
            memory_only: true,
        }
    }

    /// Another instance holds the lock (or the folder is unusable): nothing is read or written.
    pub(super) fn is_memory_only(&self) -> bool {
        self.memory_only
    }

    /// The minute and hour rings of `key`. Empty when there is no file or it is damaged.
    pub(super) fn load_disk(&self, key: &str) -> Tiered<DiskPoint> {
        let mut tiered = Tiered::new(120, 1440, 672);
        if !self.memory_only {
            let load = |tier: u8, cap: usize| {
                ringfile::load::<DiskPoint>(
                    &series_file(&self.dir, "disk", key, tier),
                    key,
                    tier,
                    cap,
                )
            };
            tiered.minute = load(0, 1440);
            tiered.hour = load(1, 672);
        }
        tiered
    }

    /// Write both rings of `key`. A memory-only store writes nothing.
    pub(super) fn save_disk(&self, key: &str, tiered: &Tiered<DiskPoint>) -> io::Result<()> {
        if self.memory_only {
            return Ok(());
        }
        let path = |tier| series_file(&self.dir, "disk", key, tier);
        ringfile::save_atomic(&path(0), key, 0, &tiered.minute)?;
        ringfile::save_atomic(&path(1), key, 1, &tiered.hour)
    }

    /// Delete the files of `key` (after its ring moved to another key).
    pub(super) fn remove_disk(&self, key: &str) {
        if !self.memory_only {
            for tier in [0, 1] {
                let _ = fs::remove_file(series_file(&self.dir, "disk", key, tier));
            }
        }
    }

    /// The hour ring of the volume mounted at `mount`.
    pub(super) fn load_volume(&self, mount: &str) -> Ring<VolumePoint> {
        if self.memory_only {
            return Ring::new(VOLUME_CAP);
        }
        ringfile::load(
            &series_file(&self.dir, "vol", mount, 1),
            mount,
            1,
            VOLUME_CAP,
        )
    }

    /// Write the hour ring of a volume.
    pub(super) fn save_volume(&self, mount: &str, ring: &Ring<VolumePoint>) -> io::Result<()> {
        if self.memory_only {
            return Ok(());
        }
        ringfile::save_atomic(&series_file(&self.dir, "vol", mount, 1), mount, 1, ring)
    }

    /// Delete series not written for 30 days, then the oldest beyond 16 disks and 32 volumes.
    pub(super) fn prune(&self, now: SystemTime) {
        if self.memory_only {
            return;
        }
        for (prefix, max) in [("disk-", MAX_DISKS), ("vol-", MAX_VOLUMES)] {
            let mut series: Vec<(SystemTime, Vec<PathBuf>)> =
                series_of(&self.dir, prefix).into_values().collect();
            series.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
            for (index, (at, files)) in series.into_iter().enumerate() {
                let old = now.duration_since(at).is_ok_and(|age| age > KEEP);
                if old || index >= max {
                    files.iter().for_each(|f| drop(fs::remove_file(f)));
                }
            }
        }
    }

    /// Give the lock back so the next start does not find it.
    pub(super) fn release(&self) {
        if !self.memory_only {
            let _ = fs::remove_file(self.dir.join(".lock"));
        }
    }
}

/// `stem -> (newest write, files)` of every `prefix*.m|h.ring` (and `.bad`) in `dir`.
fn series_of(dir: &Path, prefix: &str) -> BTreeMap<String, (SystemTime, Vec<PathBuf>)> {
    let mut out: BTreeMap<String, (SystemTime, Vec<PathBuf>)> = BTreeMap::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.split('.').next())
        else {
            continue;
        };
        if !name.contains(".ring") {
            continue;
        }
        let at = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let slot = out
            .entry(stem.to_owned())
            .or_insert((SystemTime::UNIX_EPOCH, Vec::new()));
        slot.0 = slot.0.max(at);
        slot.1.push(entry.path());
    }
    out
}

/// Create `.lock` holding our process id. A lock whose holder is gone is taken over.
fn take_lock(dir: &Path, pid: u32, alive: &dyn Fn(u32) -> bool) -> bool {
    let path = dir.join(".lock");
    for _ in 0..2 {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(pid.to_string().as_bytes()).is_ok(),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let holder = fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.trim().parse::<u32>().ok());
                if holder.is_some_and(|holder| holder != pid && alive(holder)) {
                    return false;
                }
                if fs::remove_file(&path).is_err() {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
