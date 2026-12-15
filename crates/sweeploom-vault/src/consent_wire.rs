//! The JSON request lines of the SweepLoom GUI control pipe, version 1. One request line from the
//! client, one answer line ([`crate::consent_answer`]) from the GUI on the same connection.
//!
//! ```text
//! {"v":1,"op":"consent","id":"…","kind":"token|password","name":"…","detail":"…","binding":"<64 hex>"}
//! {"v":1,"op":"consent","id":"…","kind":"passkey","name":"…","detail":"…","binding":"<64 hex>",
//!  "rp_id":"example.com","user_name":"…"}
//!   -> {"v":1,"result":"approved|denied|timeout"}
//! {"v":1,"op":"approve","id":"…","passphrase":"…"}   -> {"v":1,"ok":true|false}
//! {"v":1,"op":"deny","id":"…"}                        -> {"v":1,"ok":true|false}
//! {"v":1,"op":"show","id":"…"}                        -> {"v":1,"rows":[row]}  (empty: no such id)
//! {"v":1,"op":"list"}                                 -> {"v":1,"rows":[row, …]}
//! ```
//!
//! `binding` ties the request to the requester's vault ([`Pending::bind`]); `rp_id` and
//! `user_name` come with a passkey request only, `rp_id` a host name. Decoding is strict: unknown
//! fields, another version, an unknown kind, a missing or extra field or an oversized one is an
//! error, and the GUI closes the connection.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::consent::{Pending, valid_id};
use crate::consent_check::{has_control, valid_binding, valid_host};
use crate::{Error, Result};

/// The protocol version both ends speak.
pub const WIRE_VERSION: u64 = 1;

/// What a waiter or `sweeploom vault approve` says when the GUI cannot be reached or verified.
pub const GUI_MISSING: &str = "SweepLoom GUI not found; open it to approve";

pub(crate) const MAX_NAME: usize = 256;
const MAX_DETAIL: usize = 1024;
const MAX_PASSPHRASE: usize = 4096;

/// One request to the GUI.
#[derive(Debug, PartialEq, Eq)]
pub enum ControlRequest {
    /// Show this call to a person and answer with a [`crate::ControlOutcome`].
    Consent(Pending),
    /// Approve `id` after the GUI checked `passphrase` against the vault and the request's binding.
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
    /// The GUI's own row for `id`, read-only.
    Show {
        /// The request.
        id: String,
    },
    /// The GUI's rows of every waiting request, read-only.
    List,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    v: u64,
    op: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    binding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    rp_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    user_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    passphrase: Option<String>,
}

impl Wire {
    /// No field beyond `v`, `op` and `id`.
    fn bare(&self) -> bool {
        self.kind.is_none()
            && self.name.is_none()
            && self.detail.is_none()
            && self.binding.is_none()
            && self.rp_id.is_none()
            && self.user_name.is_none()
    }
}

fn bad(text: &str) -> Error {
    Error::Bad(format!("control pipe: {text}"))
}

pub(crate) fn known_kind(kind: &str) -> bool {
    matches!(kind, "token" | "password" | "passkey")
}

/// An account name a passkey request may carry: short, no control characters.
pub(crate) fn valid_user(user: &str) -> bool {
    !user.is_empty() && user.chars().count() <= MAX_NAME && !has_control(user)
}

impl ControlRequest {
    /// The line to send, without the newline. Wiped on drop: it can hold a passphrase.
    #[must_use]
    pub fn encode(&self) -> Zeroizing<String> {
        let (op, id) = match self {
            Self::Consent(row) => ("consent", Some(row.id.clone())),
            Self::Approve { id, .. } => ("approve", Some(id.clone())),
            Self::Deny { id } => ("deny", Some(id.clone())),
            Self::Show { id } => ("show", Some(id.clone())),
            Self::List => ("list", None),
        };
        let mut wire = Wire {
            v: WIRE_VERSION,
            op: op.to_owned(),
            id,
            ..Wire::default()
        };
        match self {
            Self::Consent(row) => {
                wire.kind = Some(row.op.clone());
                wire.name = Some(row.name.clone());
                wire.detail = Some(row.detail.clone());
                wire.binding = Some(row.binding.clone());
                wire.rp_id.clone_from(&row.rp_id);
                wire.user_name.clone_from(&row.user_name);
            }
            Self::Approve { passphrase, .. } => {
                wire.passphrase = Some(passphrase.as_str().to_owned());
            }
            _ => {}
        }
        let line = serde_json::to_string(&wire).unwrap_or_default();
        if let Some(pass) = wire.passphrase.as_mut() {
            zeroize::Zeroize::zeroize(pass);
        }
        Zeroizing::new(line)
    }

    /// Parse one line. Anything but a well-formed version 1 request is an error.
    pub fn decode(line: &str) -> Result<Self> {
        let mut wire: Wire = serde_json::from_str(line).map_err(|_| bad("malformed"))?;
        let passphrase = wire.passphrase.take().map(Zeroizing::new);
        if wire.v != WIRE_VERSION {
            return Err(bad("unsupported version; update SweepLoom"));
        }
        if wire.op == "list" {
            return if wire.id.is_none() && wire.bare() && passphrase.is_none() {
                Ok(Self::List)
            } else {
                Err(bad("bad request"))
            };
        }
        let id = wire.id.take().filter(|id| valid_id(id));
        let Some(id) = id else {
            return Err(bad("bad id"));
        };
        match (wire.op.as_str(), passphrase) {
            ("consent", None) => consent(id, wire).map(Self::Consent),
            ("approve", Some(passphrase)) if wire.bare() && passphrase.len() <= MAX_PASSPHRASE => {
                Ok(Self::Approve { id, passphrase })
            }
            ("deny", None) if wire.bare() => Ok(Self::Deny { id }),
            ("show", None) if wire.bare() => Ok(Self::Show { id }),
            _ => Err(bad("bad request")),
        }
    }
}

/// The consent fields, all present and in bounds; the passkey fields exactly when `kind` is
/// `passkey`.
fn consent(id: String, wire: Wire) -> Result<Pending> {
    let (Some(kind), Some(name), Some(detail), Some(binding)) =
        (wire.kind, wire.name, wire.detail, wire.binding)
    else {
        return Err(bad("bad request"));
    };
    let fits = known_kind(&kind)
        && name.chars().count() <= MAX_NAME
        && detail.chars().count() <= MAX_DETAIL
        && valid_binding(&binding);
    if !fits {
        return Err(bad("bad request"));
    }
    let (rp_id, user_name) = match (kind == "passkey", wire.rp_id, wire.user_name) {
        (true, Some(rp), Some(user)) if valid_host(&rp) && valid_user(&user) => {
            (Some(rp), Some(user))
        }
        (false, None, None) => (None, None),
        _ => return Err(bad("bad request")),
    };
    Ok(Pending {
        id,
        op: kind,
        name,
        detail,
        rp_id,
        user_name,
        binding,
    })
}

#[cfg(test)]
#[path = "consent_wire_tests.rs"]
mod tests;
