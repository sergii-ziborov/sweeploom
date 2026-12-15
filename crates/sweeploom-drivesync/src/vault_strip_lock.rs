//! Is a vault's write lock held right now? The same primitive the vault takes it with: on
//! Windows an open with no sharing, elsewhere `try_lock`. A lock file nobody holds is only a
//! file: an older folder job copied it next to a vault file.

use std::io;
use std::path::Path;

/// True when another handle holds `lock` (the vault is being written, or someone has the file
/// open). A missing file is not held. A refused open counts as held: the folder is left alone.
pub(crate) fn lock_held(lock: &Path) -> io::Result<bool> {
    match probe(lock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        other => other,
    }
}

#[cfg(windows)]
fn probe(lock: &Path) -> io::Result<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    // Read access only, never create: a read-only lock file still opens, nothing is written.
    match std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(lock)
    {
        Ok(_) => Ok(false),
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(SHARING_VIOLATION | LOCK_VIOLATION | ACCESS_DENIED)
            ) =>
        {
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

#[cfg(not(windows))]
#[allow(clippy::incompatible_msrv)]
fn probe(lock: &Path) -> io::Result<bool> {
    let file = std::fs::OpenOptions::new().read(true).open(lock)?;
    match file.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// The lock taken as the vault takes it, for tests.
#[cfg(all(test, windows))]
pub(crate) fn hold(lock: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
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
pub(crate) fn hold(lock: &Path) -> std::fs::File {
    let file = std::fs::OpenOptions::new()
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
    fn a_lock_file_is_held_only_while_a_writer_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("vault.slv.lock");
        assert!(!lock_held(&lock).unwrap(), "missing");
        std::fs::write(&lock, b"").unwrap();
        assert!(!lock_held(&lock).unwrap(), "a copied lock nobody holds");
        let held = hold(&lock);
        assert!(lock_held(&lock).unwrap());
        drop(held);
        assert!(!lock_held(&lock).unwrap());
    }
}
