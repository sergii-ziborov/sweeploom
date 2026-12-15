//! The answer lines of the SweepLoom GUI control pipe, version 1 (requests: [`crate::consent_wire`]).
//!
//! ```text
//! consent       -> {"v":1,"result":"approved|denied|timeout"}
//! approve, deny -> {"v":1,"ok":true|false}
//! show, list    -> {"v":1,"rows":[{"id":"…","op":"…","name":"…","rp_id":"…","user_name":"…",
//!                                  "process":"name.exe (pid N)","age_s":N}, …]}
//! ```
//!
//! A row is the GUI's own record: the name already cleaned of control characters and cut, the
//! relying party a host name, the process from the pipe's client PID. Decoding is strict.

use serde::{Deserialize, Serialize};

use crate::consent::valid_id;
use crate::consent_check::{has_control, valid_host};
use crate::consent_wire::{MAX_NAME, WIRE_VERSION, known_kind, valid_user};
use crate::{Error, Result};

/// Most rows one answer may hold.
const MAX_ROWS: usize = 16;

/// The GUI's answer to a consent request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlOutcome {
    /// A person approved.
    Approved,
    /// A person denied, or the GUI refused the request (too many, backoff, another vault).
    Denied,
    /// Nobody decided in time.
    Timeout,
}

/// One waiting request as the GUI holds it, for `sweeploom vault approve` and `pending`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlRow {
    /// Id to approve or deny.
    pub id: String,
    /// `token`, `password` or `passkey`.
    pub op: String,
    /// Item name, cleaned and cut by the GUI.
    pub name: String,
    /// Relying party of a passkey request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rp_id: Option<String>,
    /// Account name of a passkey request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    /// The requesting process, `name.exe (pid N)`, when the GUI could tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    /// Seconds the request has waited.
    pub age_s: u64,
}

impl ControlRow {
    fn fits(&self) -> bool {
        valid_id(&self.id)
            && known_kind(&self.op)
            && self.name.chars().count() <= MAX_NAME
            && !has_control(&self.name)
            && self.rp_id.as_deref().is_none_or(valid_host)
            && self.user_name.as_deref().is_none_or(valid_user)
            && self
                .process
                .as_deref()
                .is_none_or(|text| text.chars().count() <= MAX_NAME && !has_control(text))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    v: u64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    rows: Option<Vec<ControlRow>>,
}

impl Answer {
    fn new() -> Self {
        Self {
            v: WIRE_VERSION,
            result: None,
            ok: None,
            rows: None,
        }
    }

    fn parse(line: &str) -> Result<Self> {
        let answer: Self = serde_json::from_str(line).map_err(|_| bad("malformed"))?;
        if answer.v == WIRE_VERSION {
            Ok(answer)
        } else {
            Err(bad("bad answer"))
        }
    }

    fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

fn bad(text: &str) -> Error {
    Error::Bad(format!("control pipe: {text}"))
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
        let mut answer = Answer::new();
        answer.result = Some(self.word().to_owned());
        answer.encode()
    }

    /// Parse an answer line.
    pub fn decode(line: &str) -> Result<Self> {
        let answer = Answer::parse(line)?;
        match (answer.result.as_deref(), answer.ok, answer.rows) {
            (Some("approved"), None, None) => Ok(Self::Approved),
            (Some("denied"), None, None) => Ok(Self::Denied),
            (Some("timeout"), None, None) => Ok(Self::Timeout),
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
    let mut answer = Answer::new();
    answer.ok = Some(ok);
    answer.encode()
}

/// Parse an approve or deny answer.
pub fn decode_ok(line: &str) -> Result<bool> {
    let answer = Answer::parse(line)?;
    match (answer.result, answer.ok, answer.rows) {
        (None, Some(ok), None) => Ok(ok),
        _ => Err(bad("bad answer")),
    }
}

/// The answer line to show or list.
#[must_use]
pub fn encode_rows(rows: &[ControlRow]) -> String {
    let mut answer = Answer::new();
    answer.rows = Some(rows.iter().take(MAX_ROWS).cloned().collect());
    answer.encode()
}

/// Parse a show or list answer. A row out of bounds fails the whole answer.
pub fn decode_rows(line: &str) -> Result<Vec<ControlRow>> {
    let answer = Answer::parse(line)?;
    match (answer.result, answer.ok, answer.rows) {
        (None, None, Some(rows)) if rows.len() <= MAX_ROWS && rows.iter().all(ControlRow::fits) => {
            Ok(rows)
        }
        _ => Err(bad("bad answer")),
    }
}
