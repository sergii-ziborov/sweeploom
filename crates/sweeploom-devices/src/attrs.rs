//! Per-thread background I/O mode and the hidden attribute of the metadata folder.

use std::io;
use std::path::Path;

/// Low-priority background disk I/O for the current thread while alive. A no-op off Windows.
#[must_use]
pub struct BackgroundIo {
    active: bool,
}

/// Start background I/O mode for this thread; it ends when the value drops.
pub fn background_io() -> BackgroundIo {
    #[cfg(windows)]
    {
        BackgroundIo {
            active: win::set_mode(win::BEGIN),
        }
    }
    #[cfg(not(windows))]
    {
        BackgroundIo { active: false }
    }
}

impl Drop for BackgroundIo {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.active {
            win::set_mode(win::END);
        }
        self.active = false;
    }
}

impl BackgroundIo {
    /// True when Windows accepted background mode for this thread.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// Set the hidden and system attributes on Windows (the other attributes stay); nothing
/// elsewhere.
pub fn set_hidden(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        win::set_hidden(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::path::Path;

    use windows_sys::Win32::Storage::FileSystem::{
        GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};

    use crate::win_volume::wide;

    /// `THREAD_MODE_BACKGROUND_BEGIN`.
    pub(super) const BEGIN: i32 = 0x0001_0000;
    /// `THREAD_MODE_BACKGROUND_END`.
    pub(super) const END: i32 = 0x0002_0000;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;

    pub(super) fn set_mode(mode: i32) -> bool {
        // SAFETY: the pseudo handle of the current thread is always valid.
        unsafe { SetThreadPriority(GetCurrentThread(), mode) != 0 }
    }

    pub(super) fn set_hidden(path: &Path) -> io::Result<()> {
        let name = wide(&path.to_string_lossy());
        // SAFETY: `name` is a NUL terminated buffer that outlives both calls.
        unsafe {
            let current = GetFileAttributesW(name.as_ptr());
            if current == INVALID_FILE_ATTRIBUTES {
                return Err(io::Error::last_os_error());
            }
            if SetFileAttributesW(name.as_ptr(), current | HIDDEN | SYSTEM) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}
