//! `WinRunner`: starts the elevated helper and relays its events. Owner: D2.
//!
//! On its own thread: `Phase(Permission)`, the `runas` launch (blocking while the prompt
//! shows), the pipe connection with the server PID check, `go`, then every helper line as
//! an event until `done`. A cancel request becomes a `cancel` line. The end without `done`
//! becomes `Lost` with the helper's exit code in words. Filling the request and relaying
//! lines are pure and tested.

use crossbeam_channel::Sender;

use crate::model_plan::{OpEvent, OpRequest};
use crate::protocol::{self, exit_text};
use crate::{DiskError, OpHandle, OpRunner};

/// Runs operations through the elevated helper.
pub struct WinRunner;

/// Fill what only the runner knows: a fresh id when the given one is not valid, the pipe
/// name, the user's SID, this process's id, and the time when none was set.
#[must_use]
pub fn fill(mut request: OpRequest, sid: String, pid: u32, now_ms: u64) -> OpRequest {
    let valid_id = request.id.len() == 32
        && request
            .id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !valid_id {
        request.id = protocol::new_id();
    }
    request.v = protocol::VERSION;
    request.pipe = protocol::pipe_name(&request.id);
    request.client_sid = sid;
    request.client_pid = pid;
    if request.issued_ms == 0 {
        request.issued_ms = now_ms;
    }
    request
}

/// How the relay of helper lines ended.
#[derive(Debug, PartialEq)]
pub enum Ending {
    /// A `done` or `blocked` line arrived.
    Finished,
    /// The pipe closed first.
    Closed,
    /// A line was too long or not understood, or the pipe failed.
    Broken(String),
}

/// Read helper lines with `read` (0 bytes means closed) and send each event to `tx` until a
/// final one.
pub fn relay(
    read: &mut dyn FnMut(&mut [u8]) -> Result<usize, DiskError>,
    tx: &Sender<OpEvent>,
) -> Ending {
    let mut lines = super::pipe::Lines::default();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let count = match read(&mut buffer) {
            Ok(0) => return Ending::Closed,
            Ok(count) => count,
            Err(error) => return Ending::Broken(error.to_string()),
        };
        let complete = match lines.feed(&buffer[..count]) {
            Ok(complete) => complete,
            Err(error) => return Ending::Broken(error.to_string()),
        };
        for line in complete.iter().filter(|l| !l.trim().is_empty()) {
            let event = match protocol::parse_event(line) {
                Ok(event) => event,
                Err(DiskError::Unsupported(_)) => continue,
                Err(error) => return Ending::Broken(error.to_string()),
            };
            let last = matches!(event, OpEvent::Done { .. } | OpEvent::Blocked(_));
            let _ = tx.send(event);
            if last {
                return Ending::Finished;
            }
        }
    }
}

/// The event that closes a relay that ended without `done`.
#[must_use]
pub fn lost(ending: &Ending, exit_code: Option<i32>) -> Option<OpEvent> {
    match (ending, exit_code) {
        (Ending::Finished, _) => None,
        (Ending::Broken(text), _) => Some(OpEvent::Lost(format!(
            "The helper sent something SweepLoom could not read ({text})."
        ))),
        (Ending::Closed, Some(code)) => Some(OpEvent::Lost(exit_text(code))),
        (Ending::Closed, None) => Some(OpEvent::Lost(
            "The helper stopped answering. The layout was read again.".to_owned(),
        )),
    }
}

impl OpRunner for WinRunner {
    fn start(&self, request: OpRequest) -> Result<OpHandle, DiskError> {
        // A request that could never pass the helper's checks starts nothing.
        if request.fingerprint.len() != 16 || request.target.disk.unique.is_empty() {
            return Err(DiskError::Unsupported("the request is not valid"));
        }
        #[cfg(windows)]
        {
            sys::start(request)
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Err(DiskError::Unsupported("disk changes are Windows only"))
        }
    }
}

#[cfg(windows)]
#[path = "runner_sys.rs"]
mod sys;

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
