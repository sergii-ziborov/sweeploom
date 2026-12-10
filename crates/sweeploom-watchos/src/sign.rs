//! Code signatures of executables (read-only). Owner: package W2. **Stub.**
//!
//! Windows will use `WinVerifyTrust` with no revocation check and no UI; macOS `SecStaticCode`;
//! Linux has no app signatures and answers `Unknown`.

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

/// Check `path`. The P0 stub always answers [`Signature::Unknown`].
#[must_use]
pub fn check(path: &Path) -> Signature {
    let _ = path;
    Signature::Unknown
}
