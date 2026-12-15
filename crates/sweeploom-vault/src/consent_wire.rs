//! The JSON lines of the SweepLoom GUI control pipe, version 1. One request line from the client,
//! one answer line from the GUI on the same connection.
//!
//! ```text
//! {"v":1,"op":"consent","id":"…","kind":"token|password|passkey","name":"…","detail":"…"}
//!   -> {"v":1,"result":"approved|denied|timeout"}
//! {"v":1,"op":"approve","id":"…","passphrase":"…"}   -> {"v":1,"ok":true|false}
//! {"v":1,"op":"deny","id":"…"}                        -> {"v":1,"ok":true|false}
//! ```
//!
//! Decoding is strict: unknown fields, another version, an unknown kind or an oversized field is
//! an error, and the GUI closes the connection.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::consent::{Pending, valid_id};
use crate::{Error, Result};

/// The protocol version both ends speak.
pub const WIRE_VERSION: u64 = 1;

/// What a waiter or `sweeploom vault approve` says when the GUI cannot be reached or verified.
pub const GUI_MISSING: &str = "SweepLoom GUI not found; open it to approve";

const MAX_NAME: usize = 256;
const MAX_DETAIL: usize = 1024;
const MAX_PASSPHRASE: usize = 4096;

/// One request to the GUI.
#[derive(Debug, PartialEq, Eq)]
pub enum ControlRequest {
    /// Show this call to a person and answer with a [`ControlOutcome`].
    Consent(Pending),
    /// Approve `id` after the GUI checked `passphrase` against the vault.
    Approve {
        /// The request.
        id: String,
        /// The vault passphrase, typed at a terminal.
        passphrase: Zeroizing<String>,
    },
    /// Deny `id`. Anyone may: it only removes access.
    Deny {
        /// The request.
        id: String,
    },
}

/// The GUI's answer to a consent request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlOutcome {
    /// A person approved.
    Approved,
    /// A person denied, or the GUI refused the request (too many, backoff).
    Denied,
    /// Nobody decided in time.
    Timeout,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire<'a> {
    v: u64,
    op: &'a str,
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    kind: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    passphrase: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer<'a> {
    v: u64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    result: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    ok: Option<bool>,
}

fn bad(text: &str) -> Error {
    Error::Bad(format!("control pipe: {text}"))
}

fn known_kind(kind: &str) -> bool {
    matches!(kind, "token" | "password" | "passkey")
}

impl ControlRequest {
    /// The line to send, without the newline. Wiped on drop: it can hold a passphrase.
    #[must_use]
    pub fn encode(&self) -> Zeroizing<String> {
        let mut wire = match self {
            Self::Consent(row) => Wire {
                v: WIRE_VERSION,
                op: "consent",
                id: &row.id,
                kind: Some(&row.op),
                name: Some(row.name.clone()),
                detail: Some(row.detail.clone()),
                passphrase: None,
            },
            Self::Approve { id, passphrase } => Wire {
                v: WIRE_VERSION,
                op: "approve",
                id,
                kind: None,
                name: None,
                detail: None,
                passphrase: Some(passphrase.as_str().to_owned()),
            },
            Self::Deny { id } => Wire {
                v: WIRE_VERSION,
                op: "deny",
                id,
                kind: None,
                name: None,
                detail: None,
                passphrase: None,
            },
        };
        let line = serde_json::to_string(&wire).unwrap_or_default();
        if let Some(pass) = wire.passphrase.as_mut() {
            zeroize::Zeroize::zeroize(pass);
        }
        Zeroizing::new(line)
    }

    /// Parse one line. Anything but a well-formed version 1 request is an error.
    pub fn decode(line: &str) -> Result<Self> {
        let mut wire: Wire<'_> = serde_json::from_str(line).map_err(|_| bad("malformed"))?;
        let passphrase = wire.passphrase.take().map(Zeroizing::new);
        if wire.v != WIRE_VERSION {
            return Err(bad("unsupported version; update SweepLoom"));
        }
        if !valid_id(wire.id) {
            return Err(bad("bad id"));
        }
        let id = wire.id.to_owned();
        match (wire.op, wire.kind, wire.name, wire.detail, passphrase) {
            ("consent", Some(kind), Some(name), Some(detail), None)
                if known_kind(kind)
                    && name.chars().count() <= MAX_NAME
                    && detail.chars().count() <= MAX_DETAIL =>
            {
                Ok(Self::Consent(Pending {
                    id,
                    op: kind.to_owned(),
                    name,
                    detail,
                }))
            }
            ("approve", None, None, None, Some(passphrase))
                if passphrase.len() <= MAX_PASSPHRASE =>
            {
                Ok(Self::Approve { id, passphrase })
            }
            ("deny", None, None, None, None) => Ok(Self::Deny { id }),
            _ => Err(bad("bad request")),
        }
    }
}

impl ControlOutcome {
    fn word(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::Timeout => "timeout",
        }
    }

    /// The answer line, without the newline.
    #[must_use]
    pub fn encode(self) -> String {
        let answer = Answer {
            v: WIRE_VERSION,
            result: Some(self.word()),
            ok: None,
        };
        serde_json::to_string(&answer).unwrap_or_default()
    }

    /// Parse an answer line.
    pub fn decode(line: &str) -> Result<Self> {
        let answer: Answer<'_> = serde_json::from_str(line).map_err(|_| bad("malformed"))?;
        match (answer.v, answer.result, answer.ok) {
            (WIRE_VERSION, Some("approved"), None) => Ok(Self::Approved),
            (WIRE_VERSION, Some("denied"), None) => Ok(Self::Denied),
            (WIRE_VERSION, Some("timeout"), None) => Ok(Self::Timeout),
            _ => Err(bad("bad answer")),
        }
    }

    /// As a vault result: only `Approved` is `Ok`.
    pub fn into_result(self) -> Result<()> {
        match self {
            Self::Approved => Ok(()),
            Self::Denied => Err(Error::Denied),
            Self::Timeout => Err(Error::Timeout),
        }
    }
}

/// The answer line to approve or deny.
#[must_use]
pub fn encode_ok(ok: bool) -> String {
    let answer = Answer {
        v: WIRE_VERSION,
        result: None,
        ok: Some(ok),
    };
    serde_json::to_string(&answer).unwrap_or_default()
}

/// Parse an approve or deny answer.
pub fn decode_ok(line: &str) -> Result<bool> {
    let answer: Answer<'_> = serde_json::from_str(line).map_err(|_| bad("malformed"))?;
    match (answer.v, answer.result, answer.ok) {
        (WIRE_VERSION, None, Some(ok)) => Ok(ok),
        _ => Err(bad("bad answer")),
    }
}

#[cfg(test)]
#[path = "consent_wire_tests.rs"]
mod tests;
