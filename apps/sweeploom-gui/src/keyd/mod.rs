//! The GUI end of the control pipe (Phase 0 of the PQ-keys design: consent only).
//!
//! The app is the only place an MCP vault request is decided. MCP waiters and
//! `sweeploom vault approve|deny` connect to `\\.\pipe\sweeploom-keyd-<SID>`; the requests wait
//! in one [`Hub`] that the Vault screen lists and answers. No file can approve anything.

mod control;
mod hub;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[cfg(test)]
pub(crate) use control::{PassCheck, VaultPass};
#[cfg(test)]
pub(crate) use hub::Admit;
pub(crate) use hub::{Hub, Request, Settle};

/// Request files older than this are left from a crash or an old version.
const STALE: Duration = Duration::from_secs(600);

static HUB: OnceLock<Hub> = OnceLock::new();
#[cfg_attr(not(windows), allow(dead_code))]
static PASS: control::VaultPass = control::VaultPass(Mutex::new(()));

/// The requests that wait for a person in this process.
pub(crate) fn hub() -> &'static Hub {
    HUB.get_or_init(|| Hub::new(hub::TIMEOUT))
}

/// Start the pipe server once, from `main`. Old decision files go first. When the pipe cannot
/// start, the Vault screen shows why. A release build whose data folder is not the Windows known
/// folder (Roaming `AppData`, env vars ignored) plus the app folder never serves it: it would
/// answer for a vault that is not the person's.
pub(crate) fn start() {
    let layout = sweeploom_vault::Layout::current();
    let _ = sweeploom_vault::clean_pending(&layout.pending_dir(), STALE);
    let root = layout.root;
    if !cfg!(windows) {
        return;
    }
    let known = sweeploom_oskit::known_folder::roaming_app_data();
    if !control::may_serve(&root, known.as_deref(), cfg!(debug_assertions)) {
        eprintln!("sweeploom keyd: {}", control::ISOLATED);
        hub().set_warning(control::ISOLATED);
        return;
    }
    #[cfg(windows)]
    if let Err(text) = control::serve(hub(), &PASS) {
        eprintln!("sweeploom keyd: {text}");
        hub().set_warning(text);
    }
}
