//! Code signatures of executables (read-only). Owner: package W2.
//!
//! Windows uses `WinVerifyTrust` with no revocation check, cached URLs only and no UI; macOS
//! `SecStaticCode`; Linux has no app signatures and answers `Unknown`.

use std::path::Path;

/// What the signature check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    /// Signed and the signature is valid.
    Valid,
    /// Signed and the signature does not verify.
    Invalid,
    /// Not signed (catalog-signed files also read as this on Windows).
    Unsigned,
    /// Could not be checked.
    Unknown,
}

#[cfg(target_os = "macos")]
#[path = "sign_mac.rs"]
mod mac;
#[cfg(windows)]
#[path = "sign_win.rs"]
mod win;

/// Check `path`. Slow (tens of ms): call it off the UI thread, and not for system files.
#[must_use]
pub fn check(path: &Path) -> Signature {
    #[cfg(windows)]
    return win::check(path);
    #[cfg(target_os = "macos")]
    return mac::check(path);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Signature::Unknown
    }
}
