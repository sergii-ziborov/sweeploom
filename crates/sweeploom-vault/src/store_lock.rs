//! Cross-process write lock: `vault.slv.lock` in the vault folder, held exclusively for
//! one load → change → replace. Windows opens it with no sharing; Unix uses `try_lock`.
//! The file is empty and never deleted.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// How long a writer waits for another SweepLoom process before `Error::Busy`.
pub(crate) const BUDGET: Duration = Duration::from_secs(5);

/// Held lock. Dropping it releases the lock.
pub(crate) struct FolderLock {
    _file: File,
}

pub(crate) fn lock_path(folder: &Path) -> PathBuf {
    folder.join("vault.slv.lock")
}

/// Take the lock, retrying with backoff 20, 40, 80 … ms up to `budget`.
pub(crate) fn acquire_within(folder: &Path, budget: Duration) -> Result<FolderLock> {
    let path = lock_path(folder);
    let start = Instant::now();
    let mut pause = Duration::from_millis(20);
    loop {
        if let Some(file) = try_open(&path)? {
            return Ok(FolderLock { _file: file });
        }
        let spent = start.elapsed();
        if spent >= budget {
            return Err(Error::Busy);
        }
        std::thread::sleep(pause.min(budget - spent));
        pause = (pause * 2).min(Duration::from_millis(640));
    }
}

pub(crate) fn acquire(folder: &Path) -> Result<FolderLock> {
    acquire_within(folder, BUDGET)
}

#[cfg(windows)]
fn try_open(path: &Path) -> Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    const ACCESS_DENIED: i32 = 5;
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(SHARING_VIOLATION | LOCK_VIOLATION | ACCESS_DENIED)
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(Error::Io(error)),
    }
}

#[cfg(not(windows))]
#[allow(clippy::incompatible_msrv)]
fn try_open(path: &Path) -> Result<Option<File>> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(Error::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_lock_makes_the_next_writer_busy_and_then_frees() {
        let dir = std::env::temp_dir().join(format!("sweeploom-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let held = acquire(&dir).unwrap();
        let started = Instant::now();
        assert!(matches!(
            acquire_within(&dir, Duration::from_millis(150)),
            Err(Error::Busy)
        ));
        assert!(started.elapsed() >= Duration::from_millis(150));
        drop(held);
        assert!(acquire_within(&dir, Duration::from_millis(150)).is_ok());
        assert!(lock_path(&dir).is_file());
        let _ = std::fs::remove_dir_all(dir);
    }
}
