//! Wire format between the GUI and the elevated helper. Owner: D2.
//!
//! **Stub.** D2 implements base64url JSON requests and one JSON object per event line.

use crate::DiskError;
use crate::model_plan::{OpEvent, OpRequest};

/// Longest request on the helper's command line.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;
/// Longest event line, in bytes.
pub const MAX_LINE_BYTES: usize = 1 << 20;

/// JSON, then base64url without padding. Refuses more than [`MAX_REQUEST_BYTES`].
pub fn encode_request(_request: &OpRequest) -> Result<String, DiskError> {
    Err(DiskError::Unsupported("stub"))
}

/// The inverse of [`encode_request`].
pub fn decode_request(_text: &str) -> Result<OpRequest, DiskError> {
    Err(DiskError::Unsupported("stub"))
}

/// One event as a JSON line (without the newline).
#[must_use]
pub fn event_line(_event: &OpEvent) -> String {
    String::new()
}

/// Read one event line.
pub fn parse_event(_line: &str) -> Result<OpEvent, DiskError> {
    Err(DiskError::Unsupported("stub"))
}
