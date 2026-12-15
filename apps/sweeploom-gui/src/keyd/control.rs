//! The control pipe server: `\\.\pipe\sweeploom-keyd-<SID>`, one request line per connection.
//!
//! The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`; when that fails another
//! program holds the name, the screen shows a warning, and nothing falls back to files. The next
//! instance is always created while the previous one is still open, so the name never lapses.
//! A consent request waits in the [`Hub`] for the person; an approve from the CLI must carry the
//! vault passphrase, which this process checks against the vault itself; a deny needs nothing.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sweeploom_vault::{ControlOutcome, ControlRequest, Layout, encode_ok};

use super::hub::{Admit, Hub, Request};

/// How long a connected client has to send its line.
const FIRST_LINE: Duration = Duration::from_secs(10);

/// Checks a vault passphrase. A trait so tests need neither Argon2 nor a vault.
pub(crate) trait PassCheck: Send + Sync {
    /// `passphrase` opens the vault of this PC.
    fn check(&self, passphrase: &str) -> bool;
}

/// The real check: the passphrase must open the vault of the unlocked session to the session's
/// own data key. That session is what the waiting MCP call reads the secret from, so a vault an
/// agent made with a passphrase it knows (and pointed the folder setting at) proves nothing.
/// One check at a time.
pub(crate) struct VaultPass(pub(crate) Mutex<()>);

impl PassCheck for VaultPass {
    fn check(&self, passphrase: &str) -> bool {
        // One Argon2 pass at a time, so a client cannot start many in parallel.
        let _one = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(Some((folder, session))) = Layout::current().load_session() else {
            return false;
        };
        sweeploom_vault::unlock(&folder, passphrase).is_ok_and(|opened| opened.same_key(&session))
    }
}

/// The process on the other end of a connection.
pub(crate) struct Client {
    /// Backoff key: the image path, lowercase.
    pub key: String,
    /// What the card shows: `name.exe (pid N)`.
    pub label: Option<String>,
}

impl Client {
    pub(crate) fn of(pid: Option<u32>, image: Option<&Path>) -> Self {
        let key = image.map_or_else(
            || "unknown".to_owned(),
            |path| path.to_string_lossy().to_lowercase(),
        );
        let file = image
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned());
        let label = match (file, pid) {
            (Some(file), Some(pid)) => Some(format!("{file} (pid {pid})")),
            (Some(file), None) => Some(file),
            (None, Some(pid)) => Some(format!("pid {pid}")),
            (None, None) => None,
        };
        Self { key, label }
    }
}

/// Answer one request line. `None`: malformed or unknown, so the connection closes unanswered.
pub(crate) fn handle(
    hub: &Hub,
    pass: &dyn PassCheck,
    line: &str,
    client: &Client,
) -> Option<String> {
    let request = ControlRequest::decode(line).ok()?;
    Some(match request {
        ControlRequest::Consent(pending) => {
            let id = pending.id.clone();
            let row = Request {
                id: pending.id,
                op: pending.op,
                name: pending.name,
                detail: pending.detail,
                process: client.label.clone(),
            };
            let outcome = match hub.admit(row, &client.key, Instant::now()) {
                Admit::Queued => hub.wait(&id),
                Admit::Full | Admit::Backoff => ControlOutcome::Denied,
            };
            if outcome == ControlOutcome::Timeout {
                eprintln!("sweeploom keyd: approval {id} timeout");
            }
            outcome.encode()
        }
        ControlRequest::Approve { id, passphrase } => {
            // The passphrase is checked first, whether or not the id waits: same work either way.
            let opens = pass.check(&passphrase);
            encode_ok(opens && hub.answer(&id, true, Instant::now()))
        }
        ControlRequest::Deny { id } => encode_ok(hub.answer(&id, false, Instant::now())),
    })
}

/// Create the first instance and start the accept thread. An error is the banner text.
#[cfg(windows)]
pub(crate) fn serve(hub: &'static Hub, pass: &'static dyn PassCheck) -> Result<(), String> {
    use sweeploom_oskit::pipe::{control_name, current_sid};

    let sid = current_sid().map_err(|error| format!("Approvals are off: {error}."))?;
    serve_on(control_name(&sid), sid, hub, pass)
}

#[cfg(windows)]
fn serve_on(
    name: String,
    sid: String,
    hub: &'static Hub,
    pass: &'static dyn PassCheck,
) -> Result<(), String> {
    use sweeploom_oskit::pipe::{Pipe, PipeError};

    let first = Pipe::serve(&name, &sid, true).map_err(|error| match error {
        PipeError::Taken => TAKEN.to_owned(),
        other => format!("Approvals are off: {other}."),
    })?;
    std::thread::Builder::new()
        .name("sweeploom-keyd".into())
        .spawn(move || accept(&name, &sid, first, hub, pass))
        .map(drop)
        .map_err(|_| "Approvals are off: the pipe thread did not start.".to_owned())
}

/// The banner when another program serves the control pipe name.
pub(crate) const TAKEN: &str = "Another program holds the SweepLoom approval pipe. MCP vault \
     requests cannot be approved until it closes and SweepLoom restarts.";

#[cfg(windows)]
fn accept(
    name: &str,
    sid: &str,
    mut listening: sweeploom_oskit::pipe::Pipe,
    hub: &'static Hub,
    pass: &'static dyn PassCheck,
) {
    use sweeploom_oskit::pipe::Pipe;

    loop {
        match listening.wait_client(Duration::from_secs(1)) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        }
        // The next instance exists before the connected one is handed off: the name never lapses.
        let next = Pipe::serve(name, sid, false);
        let connected = listening;
        let _ = std::thread::Builder::new()
            .name("sweeploom-keyd-conn".into())
            .spawn(move || connection(&connected, hub, pass));
        listening = match next.or_else(|_| reopen(name, sid)) {
            Ok(pipe) => pipe,
            Err(_) => {
                hub.set_warning(TAKEN);
                return;
            }
        };
    }
}

/// No instance of ours may be left: only a first instance is safe now. Retry while our own
/// connection threads finish.
#[cfg(windows)]
fn reopen(name: &str, sid: &str) -> Result<sweeploom_oskit::pipe::Pipe, ()> {
    use sweeploom_oskit::pipe::Pipe;

    for _ in 0..180 {
        if let Ok(pipe) = Pipe::serve(name, sid, true) {
            return Ok(pipe);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(())
}

#[cfg(windows)]
fn connection(pipe: &sweeploom_oskit::pipe::Pipe, hub: &Hub, pass: &dyn PassCheck) {
    use sweeploom_oskit::pipe::{Lines, image_of};

    let pid = pipe.client_pid();
    let image = pid.and_then(image_of);
    let client = Client::of(pid, image.as_deref());
    let mut lines = Lines::default();
    let Ok(line) = pipe.read_line(&mut lines, Instant::now() + FIRST_LINE) else {
        return;
    };
    let line = zeroize::Zeroizing::new(line);
    if let Some(reply) = handle(hub, pass, &line, &client) {
        let _ = pipe.write_line(&reply);
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
