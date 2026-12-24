//! Session v2 file shapes and the one-time move of a version 1 session file.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto;
use crate::files;
use crate::seal::SessionSeal;
use crate::store::Dek;
use crate::{Error, Result};

/// Default idle limit, also the age after which a version 1 file is dropped.
pub(super) const DEFAULT_IDLE_S: u32 = 30 * 60;
/// A last use further in the future than this means a clock set back.
pub(super) const FUTURE_MS: i64 = 5 * 60 * 1000;
/// `touch` writes at most this often.
pub(super) const TOUCH_EVERY_MS: i64 = 60 * 1000;

/// `vault-session.json`: holds the sealed key; written once at unlock.
#[derive(Serialize, Deserialize)]
pub(super) struct SessionV2 {
    pub(super) version: u8,
    pub(super) session_id: String,
    pub(super) folder: String,
    pub(super) seal: String,
    pub(super) dek: String,
    pub(super) unlocked_ms: i64,
    pub(super) idle_s: u32,
}

/// `vault-session.touch`: no secret; rewritten by `touch`.
#[derive(Serialize, Deserialize)]
pub(super) struct Touch {
    pub(super) session_id: String,
    pub(super) last_used_ms: i64,
}

#[derive(Deserialize)]
struct SessionV1 {
    folder: String,
    dek: String,
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    version: Option<u8>,
}

impl Drop for SessionV1 {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.dek);
    }
}

pub(super) fn new_session(
    seal: &dyn SessionSeal,
    folder: &Path,
    dek: &[u8; 32],
    idle_s: u32,
    unlocked_ms: i64,
) -> Result<SessionV2> {
    Ok(SessionV2 {
        version: 2,
        session_id: crypto::hex_encode(&crypto::random(16)),
        folder: folder.to_string_lossy().into_owned(),
        seal: seal.kind().to_owned(),
        dek: STANDARD.encode(seal.seal(dek)?),
        unlocked_ms,
        idle_s,
    })
}

pub(super) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|error| Error::Bad(error.to_string()))?;
    files::replace(path, &bytes)
}

/// The version 2 session at `path`. Missing or malformed means none; an OS read
/// failure stays an error so a temporary sharing/permission problem is not a lock.
pub(super) fn read_v2(path: &Path) -> Result<Option<SessionV2>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Io(error)),
    };
    let session: Option<SessionV2> = serde_json::from_slice(&bytes).ok();
    Ok(session.filter(|session| session.version == 2))
}

pub(super) fn read_touch(path: &Path) -> Result<Option<Touch>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Io(error)),
    };
    Ok(serde_json::from_slice(&bytes).ok())
}

/// Open the key. A seal this reader does not have, or bytes it cannot open, mean locked.
/// A `plain` file opens for every reader: refusing it would protect nothing.
pub(super) fn open(seal: &dyn SessionSeal, session: &SessionV2) -> Option<Dek> {
    let sealed = STANDARD.decode(&session.dek).ok()?;
    let plain = match session.seal.as_str() {
        "plain" => Zeroizing::new(sealed),
        kind if kind == seal.kind() => seal.open(&sealed).ok()?,
        _ => return None,
    };
    let bytes: [u8; 32] = plain.as_slice().try_into().ok()?;
    Some(Dek::from_bytes(bytes))
}

/// Expired after `idle_s` without use, or when the last use lies in the future.
pub(super) fn expired(idle_s: u32, last_ms: i64, now_ms: i64) -> bool {
    last_ms > now_ms.saturating_add(FUTURE_MS)
        || (idle_s > 0 && now_ms.saturating_sub(last_ms) > i64::from(idle_s) * 1000)
}

/// A version 1 file at `path`: its folder, key and age. `None` when the file is not v1.
pub(super) fn read_v1(path: &Path) -> Option<(PathBuf, Dek, i64)> {
    let bytes = Zeroizing::new(std::fs::read(path).ok()?);
    let probe: Probe = serde_json::from_slice(&bytes).ok()?;
    if probe.version.is_some() {
        return None;
    }
    let mtime = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0);
    let old: SessionV1 = serde_json::from_slice(&bytes).ok()?;
    let key = Zeroizing::new(crypto::hex_decode(&old.dek).ok()?);
    let key: [u8; 32] = key.as_slice().try_into().ok()?;
    Some((PathBuf::from(&old.folder), Dek::from_bytes(key), mtime))
}

/// Whether `path` holds something that is not a version 2 session (a v1 file).
pub(super) fn is_v1(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Probe>(&bytes).ok())
        .is_some_and(|probe| probe.version.is_none())
}
