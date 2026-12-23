//! The GUI end of the control pipe (Phase 0 of the PQ-keys design: consent only).
//!
//! The app is the only place an MCP vault request is decided. MCP waiters and
//! `sweeploom vault approve|deny` connect to `\\.\pipe\sweeploom-keyd-<SID>`; the requests wait
//! in one [`Hub`] that the Vault screen lists and answers. No file can approve anything.

mod control;
mod gate;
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
/// start, the Vault screen shows why. A release build whose data folder is not the profile's
/// default Roaming `AppData` (known folders from the shell, env vars ignored, a redirected
/// `AppData` refused) plus the app folder never serves it, with a banner that says which of the
/// two it was. That is defense in depth: the real control is the per-request vault binding.
pub(crate) fn start() {
    let layout = sweeploom_vault::Layout::current();
    let _ = sweeploom_vault::clean_pending(&layout.pending_dir(), STALE);
    let root = layout.root;
    if !cfg!(windows) {
        return;
    }
    let known = sweeploom_oskit::known_folder::roaming_app_data();
    let profile = sweeploom_oskit::known_folder::profile();
    let debug = cfg!(debug_assertions);
    if let Some(banner) = gate::refusal(&root, known.as_deref(), profile.as_deref(), debug) {
        eprintln!("sweeploom keyd: {banner}");
        hub().set_warning(banner);
    } else {
        #[cfg(windows)]
        if let Err(text) = control::serve(hub(), &PASS) {
            eprintln!("sweeploom keyd: {text}");
            hub().set_warning(text);
        }
    }
}
