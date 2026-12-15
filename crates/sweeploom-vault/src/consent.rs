//! A pending MCP call waits here until a person decides.
//!
//! The request file `<id>.json` only lists the call for `sweeploom vault pending`. It never
//! contains the secret, and nothing in the folder can approve anything: the decision comes from a
//! [`ConsentChannel`] (the SweepLoom GUI control pipe in production, an in-process approver in
//! tests). A `<id>.decision` file, written by an old version or by anything else, is ignored and
//! deleted.

use std::path::Path;
use std::time::{Duration, SystemTime};

use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::files;
use crate::{Error, Result};

/// One call waiting for a person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// Id the person approves or denies.
    pub id: String,
    /// `token`, `password` or `passkey`.
    pub op: String,
    /// Vault item name.
    pub name: String,
    /// What the person is agreeing to. No secret. Free text: the app never shows it.
    pub detail: String,
    /// Relying party of a `passkey` request (a host name); `None` for other requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rp_id: Option<String>,
    /// Account name of a `passkey` request; `None` for other requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    /// The tie to the requester's vault ([`Pending::bind`]), 64 hex characters. Sent to the app
    /// only; the request file never holds it.
    #[serde(skip)]
    pub binding: String,
}

impl Pending {
    /// A request with a fresh id and no binding yet.
    #[must_use]
    pub fn new(op: &str, name: &str, detail: &str) -> Self {
        Self {
            id: fresh_id(),
            op: op.to_owned(),
            name: name.to_owned(),
            detail: detail.to_owned(),
            ..Self::default()
        }
    }
}

/// Where a decision comes from. The only way [`wait`] can return `Ok`.
pub trait ConsentChannel {
    /// Ask a person about `request` and block for the answer: `Ok` when approved,
    /// [`Error::Denied`], [`Error::Timeout`], or an error when nobody can be asked.
    fn ask(&self, request: &Pending, timeout: Duration) -> Result<()>;
}

/// Write the request file and return the request (not bound to a vault).
pub fn submit(dir: &Path, op: &str, name: &str, detail: &str) -> Result<Pending> {
    let pending = Pending::new(op, name, detail);
    record(dir, &pending)?;
    Ok(pending)
}

/// Write the request file of `request`, for `sweeploom vault pending` only. The binding stays out.
pub fn record(dir: &Path, request: &Pending) -> Result<()> {
    if !valid_id(&request.id) {
        return Err(Error::Bad("bad approval id".to_owned()));
    }
    std::fs::create_dir_all(dir)?;
    let bytes =
        serde_json::to_vec_pretty(request).map_err(|error| Error::Bad(error.to_string()))?;
    files::replace(&dir.join(format!("{}.json", request.id)), &bytes)
}

/// Requests that wait for a person, for listing only. A row here grants nothing.
pub fn pending(dir: &Path) -> Result<Vec<Pending>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        if let Ok(row) = serde_json::from_str::<Pending>(&text) {
            rows.push(row);
        }
    }
    rows.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(rows)
}

/// Ask `channel` about `request` and block until it answers. The request file and any decision
/// file of the same id are removed whatever the answer; only the channel's answer counts.
pub fn wait(
    dir: &Path,
    request: &Pending,
    channel: &dyn ConsentChannel,
    timeout: Duration,
) -> Result<()> {
    let answer = channel.ask(request, timeout);
    let cleared = clear(dir, &request.id);
    answer?;
    cleared
}

/// Delete every decision file, and request files older than `max_age` (left by a crash or an old
/// version). Returns how many files went.
pub fn clean_pending(dir: &Path, max_age: Duration) -> Result<usize> {
    if !dir.exists() {
        return Ok(0);
    }
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let stale = match path.extension().and_then(|ext| ext.to_str()) {
            Some("decision") => true,
            Some("json") => std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .map_or(true, |at| {
                    now.duration_since(at).unwrap_or_default() >= max_age
                }),
            _ => false,
        };
        if stale && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

fn clear(dir: &Path, id: &str) -> Result<()> {
    if !valid_id(id) {
        return Err(Error::Bad("bad approval id".to_owned()));
    }
    for suffix in ["json", "decision"] {
        let path = dir.join(format!("{id}.{suffix}"));
        if path.exists() {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// An id as [`submit`] makes them: lowercase hex, at most 64 characters.
#[must_use]
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn fresh_id() -> String {
    let mut bytes = [0_u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    crate::crypto::hex_encode(&bytes)
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
