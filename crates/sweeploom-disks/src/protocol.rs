//! Wire format between the GUI and the elevated helper. Owner: D2.
//!
//! The request travels on the helper's command line as JSON in base64url without padding.
//! Events and control messages are UTF-8 JSON lines, one object per line, tagged by `t`:
//! helper to GUI `hello`, `phase`, `progress`, `log`, `blocked`, `done`; GUI to helper
//! `go` and `cancel`. An unknown `t` is skipped by readers; a malformed line is an error.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::DiskError;
use crate::model_more::Analysis;
use crate::model_ops::{Block, OpKind};
use crate::model_plan::{OpEvent, OpRequest};

#[path = "protocol_check.rs"]
mod check;

pub use check::{MAX_AGE_MS, check_time, exit_text, is_volume_path, new_id, pipe_name, validate};

/// Longest request on the helper's command line.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;
/// Longest event line, in bytes.
pub const MAX_LINE_BYTES: usize = 1 << 20;
/// Protocol version.
pub const VERSION: u32 = 1;

/// Helper exit codes.
pub mod exit {
    /// Done, the operation worked.
    pub const OK: i32 = 0;
    /// Malformed, stale or unelevated request.
    pub const MALFORMED: i32 = 2;
    /// A safety rule refused.
    pub const BLOCKED: i32 = 3;
    /// The layout changed since the plan.
    pub const CHANGED: i32 = 4;
    /// The operation failed.
    pub const FAILED: i32 = 5;
    /// The pipe or the client check failed; nothing was touched.
    pub const PIPE: i32 = 6;
}

fn parse_error(text: impl Into<String>) -> DiskError {
    DiskError::Parse(text.into())
}

/// JSON, then base64url without padding. Refuses more than [`MAX_REQUEST_BYTES`].
pub fn encode_request(request: &OpRequest) -> Result<String, DiskError> {
    let json = serde_json::to_vec(request).map_err(|e| parse_error(e.to_string()))?;
    let text = URL_SAFE_NO_PAD.encode(json);
    if text.len() > MAX_REQUEST_BYTES {
        return Err(parse_error("the request is too long"));
    }
    Ok(text)
}

/// The inverse of [`encode_request`], with every format rule of [`validate`] applied.
/// The request's age is checked separately with [`check_time`].
pub fn decode_request(text: &str) -> Result<OpRequest, DiskError> {
    if text.len() > MAX_REQUEST_BYTES {
        return Err(parse_error("the request is too long"));
    }
    let json = URL_SAFE_NO_PAD
        .decode(text.trim())
        .map_err(|e| parse_error(format!("bad base64: {e}")))?;
    let request: OpRequest =
        serde_json::from_slice(&json).map_err(|e| parse_error(format!("bad request: {e}")))?;
    validate(&request)?;
    Ok(request)
}

// Done carries a whole analysis; one line is alive at a time.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Wire {
    Declined,
    Hello {
        pid: u32,
    },
    Phase {
        phase: String,
    },
    Progress {
        pct: Option<f32>,
        text: String,
    },
    Log {
        text: String,
    },
    Blocked {
        rule: String,
        text: String,
    },
    Done {
        ok: bool,
        text: String,
        #[serde(default)]
        analysis: Option<Analysis>,
        #[serde(default)]
        fingerprint_after: Option<String>,
    },
    Lost {
        text: String,
    },
    Go {
        id: String,
    },
    Cancel,
}

const KNOWN: [&str; 10] = [
    "declined", "hello", "phase", "progress", "log", "blocked", "done", "lost", "go", "cancel",
];

/// `InUse` as `in_use`.
fn snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// `in_use` as `InUse`.
fn camel(name: &str) -> String {
    name.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

fn unit_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => snake(&name),
        _ => String::new(),
    }
}

fn from_name<T: for<'de> Deserialize<'de>>(name: &str) -> Result<T, DiskError> {
    serde_json::from_value(Value::String(camel(name)))
        .map_err(|_| parse_error(format!("unknown name {name}")))
}

fn wire_of(event: &OpEvent) -> Wire {
    match event.clone() {
        OpEvent::Declined => Wire::Declined,
        OpEvent::Hello { pid } => Wire::Hello { pid },
        OpEvent::Phase(phase) => Wire::Phase {
            phase: unit_name(&phase),
        },
        OpEvent::Progress { pct, text } => Wire::Progress { pct, text },
        OpEvent::Log(text) => Wire::Log { text },
        OpEvent::Blocked(Block { rule, text }) => Wire::Blocked {
            rule: unit_name(&rule),
            text,
        },
        OpEvent::Done {
            ok,
            text,
            analysis,
            fingerprint_after,
        } => Wire::Done {
            ok,
            text,
            analysis,
            fingerprint_after,
        },
        OpEvent::Lost(text) => Wire::Lost { text },
    }
}

fn to_line(wire: &Wire) -> String {
    serde_json::to_string(wire).unwrap_or_else(|_| r#"{"t":"lost","text":"encode"}"#.to_owned())
}

/// One event as a JSON line (without the newline).
#[must_use]
pub fn event_line(event: &OpEvent) -> String {
    to_line(&wire_of(event))
}

fn parse_wire(line: &str) -> Result<Wire, DiskError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(parse_error("the line is too long"));
    }
    let value: Value =
        serde_json::from_str(line.trim()).map_err(|e| parse_error(format!("bad line: {e}")))?;
    let tag = value
        .get("t")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !KNOWN.contains(&tag.as_str()) {
        return Err(DiskError::Unsupported("unknown message"));
    }
    serde_json::from_value(value).map_err(|e| parse_error(format!("bad {tag}: {e}")))
}

/// Read one event line. An unknown `t` is `Unsupported` (readers skip it); anything else
/// that does not parse is `Parse`.
pub fn parse_event(line: &str) -> Result<OpEvent, DiskError> {
    Ok(match parse_wire(line)? {
        Wire::Declined => OpEvent::Declined,
        Wire::Hello { pid } => OpEvent::Hello { pid },
        Wire::Phase { phase } => OpEvent::Phase(from_name(&phase)?),
        Wire::Progress { pct, text } => OpEvent::Progress { pct, text },
        Wire::Log { text } => OpEvent::Log(text),
        Wire::Blocked { rule, text } => OpEvent::Blocked(Block {
            rule: from_name(&rule)?,
            text,
        }),
        Wire::Done {
            ok,
            text,
            analysis,
            fingerprint_after,
        } => OpEvent::Done {
            ok,
            text,
            analysis,
            fingerprint_after,
        },
        Wire::Lost { text } => OpEvent::Lost(text),
        Wire::Go { .. } | Wire::Cancel => return Err(DiskError::Unsupported("control message")),
    })
}

/// A message from the GUI to the helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// Start, for the request with this id.
    Go(String),
    /// Stop, where the operation can stop safely.
    Cancel,
}

/// The `go` line for request `id`.
#[must_use]
pub fn go_line(id: &str) -> String {
    to_line(&Wire::Go { id: id.to_owned() })
}

/// The `cancel` line.
#[must_use]
pub fn cancel_line() -> String {
    to_line(&Wire::Cancel)
}

/// Read one control line.
pub fn parse_control(line: &str) -> Result<Control, DiskError> {
    match parse_wire(line)? {
        Wire::Go { id } => Ok(Control::Go(id)),
        Wire::Cancel => Ok(Control::Cancel),
        _ => Err(DiskError::Unsupported("event message")),
    }
}

/// The operation a request names, for logs: "Delete" or "Format".
#[must_use]
pub fn op_name(op: &OpKind) -> &'static str {
    match op {
        OpKind::Check => "Check",
        OpKind::Repair { .. } => "Repair",
        OpKind::Optimize { .. } => "Optimize",
        OpKind::Format { .. } => "Format",
        OpKind::Delete => "Delete",
        OpKind::NewVolume { .. } => "New volume",
        OpKind::Resize { .. } => "Resize",
        OpKind::SetLetter { .. } => "Letter",
        OpKind::SetLabel { .. } => "Label",
        OpKind::Analyze => "Analyze",
        OpKind::Clone { .. } => "Clone",
    }
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
