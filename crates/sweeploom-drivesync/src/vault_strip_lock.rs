//! The vault's write lock, taken by the arrival strip the way the vault takes it: `vault.slv.lock`
//! in the folder, opened read-write and created when missing, on Windows with no sharing,
//! elsewhere with `try_lock`. The vault holds it for one load → change → replace, so while the
//! strip holds it no vault process commits to that folder: what the strip reads there, prepares
//! and renames into place cannot overwrite a newer commit. The strip never waits for it.
//!
//! A lock file the strip created is removed again; one that was there is never deleted. On
//! Windows it is removed after the release: a vault that opened it meanwhile holds it with no
//! sharing and the delete fails, so the file stays. Elsewhere it is unlinked just before the
//! release, which leaves only the gap between a vault's `open` and its `try_lock`.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::names::VAULT_LOCK;

/// A folder's vault lock, held until dropped.
pub(crate) struct FolderLock {
    file: Option<File>,
    path: PathBuf,
    /// The strip made the file: it is removed on drop.
    created: bool,
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        if cfg!(not(windows)) && self.created {
            let _ = fs::remove_file(&self.path);
        }
        drop(self.file.take());
        if cfg!(windows) && self.created {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Take `dir`'s vault lock without waiting. `Ok(None)`: another handle holds it (a vault is being
/// written, or someone has the file open). A missing folder is a `NotFound` error.
pub(crate) fn take(dir: &Path) -> io::Result<Option<FolderLock>> {
    let path = dir.join(VAULT_LOCK);
    // Made here or opened as it was, told apart so only a file made here is removed. A file
    // deleted between the two opens is tried again.
    for _ in 0..3 {
        for created in [true, false] {
            match open(&path, created) {
                Ok(Some(file)) => {
                    let file = Some(file);
                    return Ok(Some(FolderLock {
                        file,
                        path,
                        created,
                    }));
                }
                Ok(None) => return Ok(None),
                Err(e) if created && e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) if !created && e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Err(io::Error::other("the vault lock file kept changing"))
}

/// The vault's open: read-write, no sharing. `new`: only when the file does not exist yet.
#[cfg(windows)]
fn open(path: &Path, new: bool) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    let mut options = OpenOptions::new();
    options.read(true).write(true).share_mode(0);
    if new {
        options.create_new(true);
    }
    match options.open(path) {
        Ok(file) => Ok(Some(file)),
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(SHARING_VIOLATION | LOCK_VIOLATION | ACCESS_DENIED)
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The vault's open: read-write, then `try_lock`.
#[cfg(not(windows))]
#[allow(clippy::incompatible_msrv)]
fn open(path: &Path, new: bool) -> io::Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if new {
        options.create_new(true);
    }
    let file = options.open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// True when another handle holds `dir`'s lock right now, for tests: probes and lets go.
#[cfg(test)]
pub(crate) fn lock_held(dir: &Path) -> bool {
    take(dir).unwrap().is_none()
}

/// The lock taken as the vault takes it, for tests.
#[cfg(all(test, windows))]
pub(crate) fn hold(lock: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(lock)
        .unwrap()
}

/// The lock taken as the vault takes it, for tests.
#[cfg(all(test, not(windows)))]
#[allow(clippy::incompatible_msrv)]
pub(crate) fn hold(lock: &Path) -> File {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)
        .unwrap();
    file.try_lock().unwrap();
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_made_here_goes_and_one_that_was_there_stays() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(VAULT_LOCK);
        let taken = take(dir.path()).unwrap().unwrap();
        assert!(lock.is_file() && lock_held(dir.path()), "held while taken");
        drop(taken);
        assert!(!lock.exists(), "a lock file the strip made is removed");
        fs::write(&lock, b"").unwrap();
        drop(take(dir.path()).unwrap().unwrap());
        assert!(lock.is_file(), "one that was there is kept");
        let held = hold(&lock);
        assert!(take(dir.path()).unwrap().is_none(), "the vault holds it");
        drop(held);
        assert!(!lock_held(dir.path()) && lock.is_file());
        let gone = dir.path().join("gone");
        assert_eq!(
            take(&gone).err().map(|e| e.kind()),
            Some(io::ErrorKind::NotFound)
        );
    }
}
