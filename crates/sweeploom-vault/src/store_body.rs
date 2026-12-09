//! On-disk vault header and the encrypted record list.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use crate::crypto;
use crate::files;
use crate::{Error, Result};

#[derive(Serialize, Deserialize)]
pub(super) struct FileBody {
    pub(super) version: u8,
    pub(super) memory_kib: u32,
    pub(super) iterations: u32,
    pub(super) lanes: u32,
    pub(super) salt: String,
    pub(super) dek_nonce: String,
    pub(super) dek: String,
    pub(super) body_nonce: String,
    pub(super) body: String,
    /// Platform-passkey unwrap of the same data key. Absent on older files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) prf: Option<PrfSlot>,
}

/// Public salt and credential id, plus the data key sealed by the PRF output.
#[derive(Serialize, Deserialize)]
pub(super) struct PrfSlot {
    pub(super) rp_id: String,
    pub(super) credential_id: String,
    pub(super) salt: String,
    pub(super) dek_nonce: String,
    pub(super) dek: String,
}

#[derive(Serialize, Deserialize, Default)]
pub(crate) struct Records {
    pub(crate) items: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(from = "WireRecord")]
pub(crate) struct Record {
    pub(crate) name: String,
    pub(crate) token: Option<String>,
    pub(crate) passkey: Option<StoredPasskey>,
    /// Username and password pair. Absent on older files and on other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) login: Option<StoredLogin>,
}

/// What a login record carries in the `passkey` slot on disk. A SweepLoom that
/// predates logins cannot parse it, so it refuses the vault instead of
/// rewriting the records without their `login` data.
const LOGIN_GUARD: &str = "login-needs-newer-sweeploom";

#[derive(Deserialize)]
struct WireRecord {
    name: String,
    token: Option<String>,
    #[serde(default)]
    passkey: Option<Slot>,
    #[serde(default)]
    login: Option<StoredLogin>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Slot {
    Key(StoredPasskey),
    Guard(#[allow(dead_code)] String),
}

impl From<WireRecord> for Record {
    fn from(wire: WireRecord) -> Self {
        Self {
            name: wire.name,
            token: wire.token,
            passkey: match wire.passkey {
                Some(Slot::Key(key)) => Some(key),
                _ => None,
            },
            login: wire.login,
        }
    }
}

impl Serialize for Record {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct("Record", 4)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("token", &self.token)?;
        if self.login.is_some() {
            out.serialize_field("passkey", LOGIN_GUARD)?;
            out.serialize_field("login", &self.login)?;
        } else {
            out.serialize_field("passkey", &self.passkey)?;
        }
        out.end()
    }
}

/// Stored login. `targets` are match rules, `sequence` is the typing recipe.
#[derive(Serialize, Deserialize)]
pub(crate) struct StoredLogin {
    pub(crate) username: String,
    pub(crate) password: String,
    #[serde(default)]
    pub(crate) targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sequence: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct StoredPasskey {
    pub(super) rp_id: String,
    pub(super) user_name: String,
    pub(super) user_handle: String,
    pub(super) credential_id: String,
    pub(super) public_cose: String,
    pub(super) private_pkcs8: String,
}

impl std::fmt::Debug for StoredLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredLogin")
            .field("password", &"<redacted>")
            .finish_non_exhaustive()
    }
}

pub(super) fn read_file(folder: &Path) -> Result<FileBody> {
    let path = super::vault_file(folder);
    if !path.exists() {
        return Err(Error::Missing);
    }
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|error| Error::Bad(error.to_string()))
}

pub(super) fn write_file(path: &Path, file: &FileBody) -> Result<()> {
    let text = serde_json::to_vec_pretty(file).map_err(|error| Error::Bad(error.to_string()))?;
    files::replace(path, &text)
}

pub(super) fn check_passphrase(passphrase: &str) -> Result<()> {
    if passphrase.len() < 8 {
        Err(Error::Bad(
            "passphrase must be at least 8 characters".to_owned(),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if ok {
        Ok(())
    } else {
        Err(Error::Bad(
            "item name must be 1-64 of A-Z a-z 0-9 . _ -".to_owned(),
        ))
    }
}

pub(super) fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(super) fn random_key() -> [u8; 32] {
    let bytes = crypto::random(32);
    let mut key = [0_u8; 32];
    key.copy_from_slice(&bytes);
    key
}
