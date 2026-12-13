//! `replace_file`: put a finished `.part` file in place of the old file in one step.

use std::io;
use std::path::Path;

/// Put `part` in place of `final_` and keep the old file at `backup`, as one step.
///
/// Windows: `ReplaceFileW` with `REPLACEFILE_IGNORE_MERGE_ERRORS`. Other systems: rename the
/// old file to `backup`, then `part` to `final_`. When `final_` does not exist yet, `part` is
/// simply renamed into place (`ReplaceFileW` needs an existing file).
pub fn replace_file(final_: &Path, part: &Path, backup: Option<&Path>) -> io::Result<()> {
    if std::fs::symlink_metadata(final_).is_err() {
        return std::fs::rename(part, final_);
    }
    #[cfg(windows)]
    {
        win::replace(final_, part, backup)
    }
    #[cfg(not(windows))]
    {
        if let Some(backup) = backup {
            std::fs::rename(final_, backup)?;
        }
        std::fs::rename(part, final_)
    }
}

/// Bytes free for this user on the volume that holds `path` (`GetDiskFreeSpaceExW`).
/// Other systems: `u64::MAX`, unknown.
pub fn free_space(path: &Path) -> io::Result<u64> {
    #[cfg(windows)]
    {
        win::free(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(u64::MAX)
    }
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, ReplaceFileW};

    use crate::win_volume::wide;

    /// `REPLACEFILE_IGNORE_MERGE_ERRORS`.
    const IGNORE_MERGE_ERRORS: u32 = 0x2;

    pub(super) fn replace(final_: &Path, part: &Path, backup: Option<&Path>) -> io::Result<()> {
        let replaced = wide(&final_.to_string_lossy());
        let replacement = wide(&part.to_string_lossy());
        let backup = backup.map(|path| wide(&path.to_string_lossy()));
        // SAFETY: all three paths are NUL terminated buffers that outlive the call; the
        // backup pointer is null when there is none; the two reserved arguments are null.
        let ok = unsafe {
            ReplaceFileW(
                replaced.as_ptr(),
                replacement.as_ptr(),
                backup.as_ref().map_or(null(), |b| b.as_ptr()),
                IGNORE_MERGE_ERRORS,
                null_mut(),
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn free(path: &Path) -> io::Result<u64> {
        let name = wide(&path.to_string_lossy());
        let mut available = 0_u64;
        // SAFETY: `name` is NUL terminated and outlives the call; the one out slot is a live
        // u64; the two other out pointers are null, which the API allows.
        let ok = unsafe {
            GetDiskFreeSpaceExW(name.as_ptr(), &raw mut available, null_mut(), null_mut())
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(available)
        }
    }
}
