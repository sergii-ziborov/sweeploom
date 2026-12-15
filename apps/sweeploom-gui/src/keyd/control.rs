//! The control pipe server: `\\.\pipe\sweeploom-keyd-<SID>`, one request line per connection.
//!
//! The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`; when that fails another
//! program holds the name, the screen shows a warning, and nothing falls back to files. The next
//! instance is always created while the previous one is still open, so the name never lapses.
//! A consent request waits in the [`Hub`] for the person; an approve from the CLI must carry the
//! vault passphrase, which this process checks against the vault itself, and the request's
//! binding must match the vault that passphrase opened; a deny needs nothing. `show` and `list`
//! read the hub's rows, cleaned, and change nothing.
//!
//! A release build whose data folder is not the profile's default Roaming `AppData` plus the app
//! folder, however it was moved (`SWEEPLOOM_APP_DATA`, `APPDATA`, `USERPROFILE`, or a redirected
//! `AppData`: another vault) does not serve the pipe at all: it shows [`ISOLATED`] and answers
//! nothing. That gate is defense in depth; the per-request vault binding is the real control.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sweeploom_vault::{
    ControlOutcome, ControlRequest, ControlRow, Layout, encode_ok, encode_rows, shown_text,
    valid_host,
};

use super::hub::{Admit, Hub, Request, Settle};

/// How long a connected client has to send its line.
const FIRST_LINE: Duration = Duration::from_secs(10);

/// Whether a request was bound to the vault a passphrase opened.
pub(crate) type Bound = Box<dyn Fn(&Request) -> bool>;

/// Checks a vault passphrase. A trait so tests need neither Argon2 nor a vault.
pub(crate) trait PassCheck: Send + Sync {
    /// `passphrase` opens the vault of this PC's unlocked session: the check of a request's
    /// binding against that vault. `None`: refused.
    fn open(&self, passphrase: &str) -> Option<Bound>;
}

/// The real check: the passphrase must open the vault of the unlocked session to the session's
/// own data key, and the request must be bound to that key. The binding was made by the MCP
/// call from the session it releases the secret from, so an app started on another data folder
/// (a vault an agent made with a passphrase it knows), or a session file swapped during the
/// check, approves nothing. One check at a time.
pub(crate) struct VaultPass(pub(crate) Mutex<()>);

impl PassCheck for VaultPass {
    fn open(&self, passphrase: &str) -> Option<Bound> {
        // One Argon2 pass at a time, so a client cannot start many in parallel.
        let _one = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(Some((folder, session))) = Layout::current().load_session() else {
            return None;
        };
        let opened = sweeploom_vault::unlock(&folder, passphrase).ok()?;
        if !opened.same_key(&session) {
            return None;
        }
        Some(Box::new(move |request: &Request| request.bound_to(&opened)))
    }
}

/// The banner when a release build runs on a data folder that is not the profile's own.
pub(crate) const ISOLATED: &str = "SweepLoom runs on another data folder (moved by \
     SWEEPLOOM_APP_DATA, APPDATA, USERPROFILE or a redirected AppData), so it takes no MCP \
     approvals. Start it without those changes to approve requests.";

/// The pipe may be served: in a debug build (tests, tours), or when the data folder is the
/// default one Windows gives this user plus the app's folder. `known` is the Roaming `AppData`
/// known folder and `profile` the profile folder, both read from the shell and not from the
/// environment. A release build with an environment variable that moves the data folder
/// (`SWEEPLOOM_APP_DATA`, `APPDATA`, `USERPROFILE`) lands elsewhere and serves nothing. The shell
/// follows `HKCU` User Shell Folders, which any process of this user can write, so `known` must
/// also be the profile's own `AppData\Roaming`: a redirected one serves nothing. Either folder
/// unknown: nothing is served.
///
/// This gate is defense in depth. The control that matters is the per-request vault binding: an
/// app on another vault cannot approve a request bound to yours.
pub(crate) fn may_serve(
    root: &Path,
    known: Option<&Path>,
    profile: Option<&Path>,
    debug: bool,
) -> bool {
    debug
        || known.zip(profile).is_some_and(|(known, profile)| {
            same_folder(known, &profile.join("AppData").join("Roaming"))
                && same_folder(root, &known.join(sweeploom_platform::APP_DIR))
        })
}

/// The same folder by name: canonical when the folder exists, separators and trailing ones
/// ignored, case ignored (Windows).
fn same_folder(a: &Path, b: &Path) -> bool {
    fn parts(path: &Path) -> Vec<String> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        path.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_lowercase()
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }
    parts(a) == parts(b)
}
/// The hub's rows as `show` and `list` send them: the name cleaned and cut like the card, the
/// relying party only when it is a host name. `only`: the one id `show` asks for.
pub(crate) fn rows(hub: &Hub, only: Option<&str>, now: Instant) -> Vec<ControlRow> {
    hub.listing(now)
        .into_iter()
        .filter(|(row, _)| only.is_none_or(|id| row.id == id))
        .map(|(row, waited)| ControlRow {
            id: row.id,
            op: row.op,
            name: shown_text(&row.name, 40),
            rp_id: row.rp_id.filter(|rp| valid_host(rp)),
            user_name: row.user_name.map(|user| shown_text(&user, 40)),
            process: row.process.map(|label| shown_text(&label, 64)),
            age_s: waited.as_secs(),
        })
        .collect()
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
            let row = Request::from_pending(pending, client.label.clone());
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
            // A right passphrase for a request bound to another vault denies that request.
            let approved = pass.open(&passphrase).is_some_and(|bound| {
                hub.settle(&id, |row| bound(row), Instant::now()) == Settle::Approved
            });
            encode_ok(approved)
        }
        ControlRequest::Deny { id } => encode_ok(hub.answer(&id, false, Instant::now())),
        ControlRequest::Show { id } => encode_rows(&rows(hub, Some(&id), Instant::now())),
        ControlRequest::List => encode_rows(&rows(hub, None, Instant::now())),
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
