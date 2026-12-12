//! On-disk vault header. The body is ciphertext; its plaintext formats live in
//! `body_v1` (read only) and `body_v2`.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};

use crate::crypto;
use crate::files;
use crate::{Error, Result};

/// Format this build writes.
pub(crate) const VERSION: u8 = 2;

#[derive(Serialize, Deserialize)]
pub(crate) struct FileBody {
    pub(crate) version: u8,
    /// Stable vault id, 16 hex. Absent on version 1 files; regenerated on the next write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<String>,
    /// Bumped by every write; a writer that sees it move refuses to write.
    #[serde(default)]
    pub(crate) revision: u64,
    pub(crate) memory_kib: u32,
    pub(crate) iterations: u32,
    pub(crate) lanes: u32,
    pub(crate) salt: String,
    pub(crate) dek_nonce: String,
    pub(crate) dek: String,
    pub(crate) body_nonce: String,
    pub(crate) body: String,
    /// Platform-passkey unwrap of the same data key. Absent on older files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prf: Option<PrfSlot>,
    /// Windows Hello unwraps, one per device.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) hello: Vec<HelloSlot>,
    /// Header fields of a newer SweepLoom, kept as they are on header-only writes.
    #[serde(flatten)]
    pub(crate) extra: serde_json::Map<String, serde_json::Value>,
}

/// Public salt and credential id, plus the data key sealed by the PRF output.
#[derive(Serialize, Deserialize)]
pub(crate) struct PrfSlot {
    pub(crate) rp_id: String,
    pub(crate) credential_id: String,
    pub(crate) salt: String,
    pub(crate) dek_nonce: String,
    pub(crate) dek: String,
}

/// The data key sealed by a key derived from a Windows Hello signature.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct HelloSlot {
    pub(crate) device: String,
    pub(crate) key_name: String,
    /// 64 hex characters.
    pub(crate) challenge: String,
    pub(crate) dek_nonce: String,
    pub(crate) dek: String,
    pub(crate) created_ms: i64,
}

pub(crate) fn read_file(folder: &Path) -> Result<FileBody> {
    let path = super::vault_file(folder);
    if !path.exists() {
        return Err(Error::Missing);
    }
    parse(&std::fs::read(path)?)
}

/// Parse header bytes. The header holds no secret, but the message stays generic anyway.
pub(crate) fn parse(bytes: &[u8]) -> Result<FileBody> {
    let file: FileBody = serde_json::from_slice(bytes)
        .map_err(|error| Error::Bad(format!("not a vault file ({})", error.classify_text())))?;
    if file.version > VERSION {
        return Err(Error::Newer);
    }
    Ok(file)
}

pub(crate) fn write_file(path: &Path, file: &FileBody) -> Result<()> {
    let text = serde_json::to_vec_pretty(file).map_err(|error| Error::Bad(error.to_string()))?;
    files::replace(path, &text)
}

pub(crate) fn check_passphrase(passphrase: &str) -> Result<()> {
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

pub(crate) fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(crate) fn random_key() -> [u8; 32] {
    let bytes = crypto::random(32);
    let mut key = [0_u8; 32];
    key.copy_from_slice(&bytes);
    key
}

/// A fresh 16-hex vault id.
pub(crate) fn new_id() -> String {
    crypto::hex_encode(&crypto::random(8))
}

/// Short, value-free name of a JSON error class.
trait Classify {
    fn classify_text(&self) -> &'static str;
}

impl Classify for serde_json::Error {
    fn classify_text(&self) -> &'static str {
        match self.classify() {
            serde_json::error::Category::Io => "read error",
            serde_json::error::Category::Syntax => "syntax",
            serde_json::error::Category::Data => "unexpected field",
            serde_json::error::Category::Eof => "truncated",
        }
    }
}

/// Seal sizes: XChaCha20 nonce and Poly1305 tag.
const NONCE: usize = 24;
const TAG: usize = 16;

/// Header parses, hex decodes, and every nonce, key and tag has its length. No key needed.
pub(crate) fn check_lengths(file: &FileBody) -> Result<()> {
    let bad = || Error::Bad("vault file is damaged".to_owned());
    let len = |text: &str| crypto::hex_decode(text).map(|bytes| bytes.len());
    if file.version == 0 || len(&file.salt).map_err(|_| bad())? < 8 {
        return Err(bad());
    }
    let wrapped = |nonce: &str, dek: &str| -> Result<()> {
        let ok = len(nonce).ok() == Some(NONCE) && len(dek).ok() == Some(32 + TAG);
        if ok { Ok(()) } else { Err(bad()) }
    };
    wrapped(&file.dek_nonce, &file.dek)?;
    if let Some(slot) = &file.prf {
        wrapped(&slot.dek_nonce, &slot.dek)?;
    }
    for slot in &file.hello {
        wrapped(&slot.dek_nonce, &slot.dek)?;
    }
    if len(&file.body_nonce).ok() != Some(NONCE) || len(&file.body).map_err(|_| bad())? < TAG {
        return Err(bad());
    }
    Ok(())
}

/// A fresh version 2 header for `body` sealed with `dek`, wrapped under `passphrase`.
pub(crate) fn new_file(
    passphrase: &str,
    params: crypto::KdfParams,
    dek: &[u8; 32],
    body: &[u8],
) -> Result<FileBody> {
    let salt = crypto::random(16);
    let wrapping = zeroize::Zeroizing::new(crypto::derive(passphrase, &salt, params)?);
    let (dek_nonce, dek_wrapped) = crypto::seal(&wrapping, dek)?;
    let (body_nonce, sealed) = crypto::seal(dek, body)?;
    Ok(FileBody {
        version: VERSION,
        id: Some(new_id()),
        revision: 0,
        memory_kib: params.memory_kib,
        iterations: params.iterations,
        lanes: params.lanes,
        salt: crypto::hex_encode(&salt),
        dek_nonce: crypto::hex_encode(&dek_nonce),
        dek: crypto::hex_encode(&dek_wrapped),
        body_nonce: crypto::hex_encode(&body_nonce),
        body: crypto::hex_encode(&sealed),
        prf: None,
        hello: Vec::new(),
        extra: serde_json::Map::new(),
    })
}
