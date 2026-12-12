//! Host history on disk: `app_data/metrics/host.m.ring` and `host.h.ring`, saved by the sampler
//! thread. A `host.lock` file makes a second SweepLoom instance keep its history in memory only;
//! a lock nobody refreshed for 15 minutes belongs to an instance that died and is taken over.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sweeploom_history::ringfile::{load, save_atomic};
use sweeploom_history::tiered::Tiered;

use super::history::{FAST, HOURS, HostPoint, MINUTES};

/// Series id written into the ring headers.
const ID: &str = "host";
/// A lock older than this is stale.
const STALE: Duration = Duration::from_secs(15 * 60);

/// Where the host rings live and whether this instance may write them.
pub(crate) struct Store {
    dir: PathBuf,
    owner: bool,
}

impl Store {
    /// Take the lock under `app_data/metrics`; without it, nothing is ever written.
    pub(crate) fn open(app_data: &Path) -> Self {
        let dir = app_data.join("metrics");
        let owner = fs::create_dir_all(&dir).is_ok() && take_lock(&dir.join("host.lock"));
        Self { dir, owner }
    }

    /// A store that never touches the disk.
    #[cfg(test)]
    pub(crate) fn memory() -> Self {
        Self {
            dir: PathBuf::new(),
            owner: false,
        }
    }

    /// This instance writes the files.
    #[cfg(test)]
    pub(crate) fn owner(&self) -> bool {
        self.owner
    }

    fn file(&self, tier: u8) -> PathBuf {
        self.dir.join(if tier == 0 {
            "host.m.ring"
        } else {
            "host.h.ring"
        })
    }

    /// The saved rings (empty when missing or damaged; a damaged file is set aside by `load`).
    pub(crate) fn load(&self) -> Tiered<HostPoint> {
        let mut tiered = Tiered::new(FAST, MINUTES, HOURS);
        if self.owner {
            tiered.minute = load(&self.file(0), ID, 0, MINUTES);
            tiered.hour = load(&self.file(1), ID, 1, HOURS);
        }
        tiered
    }

    /// Write both rings atomically and refresh the lock.
    pub(crate) fn save(&self, tiered: &Tiered<HostPoint>) {
        if !self.owner {
            return;
        }
        let _ = save_atomic(&self.file(0), ID, 0, &tiered.minute);
        let _ = save_atomic(&self.file(1), ID, 1, &tiered.hour);
        let _ = fs::write(self.dir.join("host.lock"), std::process::id().to_string());
    }

    /// Give the lock back (exit).
    pub(crate) fn release(&mut self) {
        if self.owner {
            let _ = fs::remove_file(self.dir.join("host.lock"));
            self.owner = false;
        }
    }
}

fn take_lock(path: &Path) -> bool {
    let fresh = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .is_ok();
    if fresh {
        let _ = fs::write(path, std::process::id().to_string());
        return true;
    }
    let age = fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok());
    if age.is_some_and(|age| age > STALE) {
        return fs::write(path, std::process::id().to_string()).is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sweeploom-host-store-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_first_instance_writes_and_a_second_one_stays_in_memory() {
        let dir = scratch("lock");
        let mut first = Store::open(&dir);
        let second = Store::open(&dir);
        assert!(first.owner() && !second.owner());
        let mut tiered = first.load();
        let point = HostPoint {
            at: 1_700_000_000,
            secs: 60,
            cpu_avg_x100: 1234,
            rx: 600,
            ..HostPoint::default()
        };
        tiered.push(point, 60.0);
        first.save(&tiered);
        second.save(&tiered);
        let again = first.load();
        assert_eq!(again.minute.len(), tiered.minute.len());
        assert_eq!(again.minute.iter().map(|p| p.rx).sum::<u64>(), 600);
        first.release();
        assert!(Store::open(&dir).owner(), "a released lock is free again");
        assert!(!Store::memory().owner());
        let _ = fs::remove_dir_all(&dir);
    }
}
