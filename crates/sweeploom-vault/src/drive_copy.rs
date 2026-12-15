//! The vault file as it goes onto a drive: the same bytes without the Windows Hello slots.
//!
//! A Hello slot wraps the data key under a key derived from an RSA signature, and the public key
//! sits on the PC. A copy that leaves the PC must not carry it. The passphrase and passkey (PRF)
//! slots stay, because a restore on another PC needs them. The body is untouched, so there is no
//! re-encryption and no key is used: this is a plain header edit.

use crate::store::body::FileBody;
use crate::{Error, Result};

/// Parse the header the way every version writes it. The version is not checked here: a newer
/// header keeps its unknown fields in `extra`, and the copy must not refuse it.
fn header(bytes: &[u8]) -> Result<FileBody> {
    serde_json::from_slice(bytes).map_err(|_| Error::Bad("not a vault file".to_owned()))
}

/// The vault file `bytes` with its `hello` array emptied and everything else kept: the other
/// slots, unknown header fields and the body. A file that has no Hello slot comes back
/// byte for byte, so stripping twice gives the same bytes. Errors when `bytes` is not a vault file.
pub fn drive_copy(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut file = header(bytes)?;
    if file.hello.is_empty() {
        return Ok(bytes.to_vec());
    }
    file.hello.clear();
    serde_json::to_vec_pretty(&file).map_err(|error| Error::Bad(error.to_string()))
}

/// The vault file `bytes` holds at least one Hello slot. False for anything that is not a vault file.
#[must_use]
pub fn has_hello(bytes: &[u8]) -> bool {
    header(bytes).is_ok_and(|file| !file.hello.is_empty())
}

#[cfg(test)]
#[path = "drive_copy_tests.rs"]
mod tests;
