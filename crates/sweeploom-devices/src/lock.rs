//! The one call that locks the PC.
//!
//! It exists only with the `real-lock` feature and never in this crate's own test build, so no
//! test of this crate can lock the PC. The GUI keeps its caller behind `cfg(not(test))` too.

#[cfg(all(feature = "real-lock", not(test)))]
use std::io;

/// Lock the Windows session. Other systems answer `Unsupported`.
#[cfg(all(feature = "real-lock", not(test)))]
pub fn lock_workstation() -> io::Result<()> {
    #[cfg(windows)]
    {
        // SAFETY: `LockWorkStation` takes no arguments and only asks Windows to lock the
        // interactive session of this process.
        if unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "locking the PC is only built for Windows",
        ))
    }
}
