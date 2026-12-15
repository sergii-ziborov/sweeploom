//! The vault file as it goes onto a drive: the same bytes without the Windows Hello slots.
//!
//! A Hello slot wraps the data key under a key derived from an RSA signature, and the public key
//! sits on the PC. A copy that leaves the PC must not carry it. The passphrase and passkey (PRF)
//! slots stay, because a restore on another PC needs them. The body is untouched, so there is no
//! re-encryption and no key is used: this is a plain header edit.
//!
//! The edit is done on the JSON value, not on the typed header: a field of a newer SweepLoom at
//! any depth (inside the PRF slot, say) must survive the copy, and the typed structs drop what
//! they do not know.

use serde_json::{Map, Value};

use crate::{Error, Result};

/// The string fields every vault header has, whatever its version.
const HEADER_FIELDS: [&str; 5] = ["salt", "dek_nonce", "dek", "body_nonce", "body"];

fn not_a_vault() -> Error {
    Error::Bad("not a vault file".to_owned())
}

/// The header as a JSON object, when it looks like a vault header. The version is not checked:
/// the copy must not refuse a newer file.
fn header(bytes: &[u8]) -> Result<Map<String, Value>> {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
        return Err(not_a_vault());
    };
    let looks = HEADER_FIELDS
        .iter()
        .all(|key| map.get(*key).is_some_and(Value::is_string));
    if looks { Ok(map) } else { Err(not_a_vault()) }
}

/// True when the header carries Hello data: a non-empty `hello` array, or a `hello` value of a
/// shape this version does not know (it is dropped too, never copied blind).
fn holds_hello(map: &Map<String, Value>) -> bool {
    match map.get("hello") {
        None | Some(Value::Null) => false,
        Some(Value::Array(slots)) => !slots.is_empty(),
        Some(_) => true,
    }
}

/// The vault file `bytes` with its `hello` slots removed and everything else kept: the other
/// slots, unknown header fields at any depth, and the body. The key goes away, as the vault
/// itself writes a header without Hello slots. A file that has no Hello slot comes back byte for
/// byte, so stripping twice gives the same bytes. Errors when `bytes` is not a vault file.
pub fn drive_copy(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut map = header(bytes)?;
    if !holds_hello(&map) {
        return Ok(bytes.to_vec());
    }
    map.remove("hello");
    serde_json::to_vec_pretty(&Value::Object(map)).map_err(|error| Error::Bad(error.to_string()))
}

/// The vault file `bytes` holds at least one Hello slot. False for anything that is not a vault file.
#[must_use]
pub fn has_hello(bytes: &[u8]) -> bool {
    header(bytes).is_ok_and(|map| holds_hello(&map))
}

#[cfg(test)]
#[path = "drive_copy_tests.rs"]
mod tests;
