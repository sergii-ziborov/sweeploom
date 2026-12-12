//! Quick fill worker threads. The password is read, typed or copied here and
//! nowhere else. Results come back over a channel and wake the UI.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, bounded};
use eframe::egui;
use sweeploom_autofill::{DEFAULT_SEQUENCE, FillRequest, parse_sequence};
use sweeploom_vault::{Layout, Login};
use zeroize::Zeroizing;

use crate::screens::ClipHold;

#[path = "screens/vault_seal.rs"]
mod vault_seal;

/// Idle limit in minutes that new sessions get (0 = never). The Vault screen keeps it current
/// from `vault_idle_min`, so an unlock here honours the same setting.
static IDLE_MIN: AtomicU32 = AtomicU32::new(30);

/// Set the idle limit for sessions this module opens.
pub(crate) fn set_idle_min(minutes: u32) {
    IDLE_MIN.store(minutes, Ordering::Relaxed);
}

fn idle() -> Option<Duration> {
    let minutes = IDLE_MIN.load(Ordering::Relaxed);
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

/// How the session key is sealed on this OS (DPAPI on Windows).
pub(crate) fn seal() -> Box<dyn sweeploom_vault::SessionSeal> {
    vault_seal::seal()
}
/// What one fill or copy should do.
pub(crate) struct Request {
    pub name: String,
    /// Target window handle. Typing needs it.
    pub window: Option<isize>,
    /// Process that owned the window when it was captured.
    pub pid: u32,
    /// Title the window must still show (browsers).
    pub title: Option<String>,
    /// Copy the password instead of typing.
    pub copy: bool,
    /// Seconds the copied password stays on the clipboard (`vault_clip_s`).
    pub clip_s: u32,
    /// Rule to add to the login once it worked.
    pub remember: Option<String>,
    /// Wait before typing so the picker can close and return focus.
    pub settle: Duration,
}

/// A finished job.
pub(crate) enum Finished {
    /// Username and password were typed.
    Typed,
    /// The password is on the clipboard until the hold is released.
    Copied(ClipHold),
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Type or copy on a worker thread. The UI polls the receiver.
pub(crate) fn spawn_fill(
    ctx: egui::Context,
    request: Request,
) -> Result<Receiver<Result<Finished, String>>, String> {
    let (tx, rx) = bounded(1);
    std::thread::Builder::new()
        .name("sweeploom-quick-fill".into())
        .spawn(move || {
            let _ = tx.send(run(&request));
            ctx.request_repaint();
        })
        .map_err(text)?;
    Ok(rx)
}

/// Open the vault on a worker thread. Argon2 is slow.
pub(crate) fn spawn_unlock(
    ctx: egui::Context,
    passphrase: Zeroizing<String>,
) -> Receiver<Result<(), String>> {
    let (tx, rx) = bounded(1);
    let worker = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("sweeploom-quick-unlock".into())
        .spawn(move || {
            let _ = worker.send(unlock(&passphrase));
            ctx.request_repaint();
        });
    if let Err(error) = spawned {
        let _ = tx.send(Err(text(error)));
    }
    rx
}

/// The device id written by the Vault screen, when this PC has one.
fn device_id(layout: &Layout) -> Option<String> {
    let text = std::fs::read_to_string(layout.local_dir().join("vault-device.json")).ok()?;
    let id = text.split('"').nth(3)?;
    (id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| id.to_owned())
}

/// This PC has a Windows Hello slot for the saved vault.
pub(crate) fn hello_slot_here(layout: &Layout) -> bool {
    let (Ok(Some(folder)), Some(device)) = (layout.folder(), device_id(layout)) else {
        return false;
    };
    matches!(sweeploom_vault::hello_slot(&folder, &device), Ok(Some(_)))
}

/// Open the vault with Windows Hello. The prompt shows; the signature wraps the key.
fn hello_unlock(layout: &Layout, folder: &std::path::Path) -> Result<sweeploom_vault::Dek, String> {
    let device = device_id(layout).ok_or("Windows Hello is not set up for this vault.")?;
    let view = sweeploom_vault::hello_slot(folder, &device)
        .map_err(text)?
        .ok_or("Windows Hello is not set up for this vault.")?;
    let signature = sweeploom_oskit::hello::sign(&view.key_name, &view.challenge).map_err(text)?;
    sweeploom_vault::unlock_hello(folder, &device, &signature).map_err(text)
}

/// An empty passphrase means Windows Hello.
fn unlock(passphrase: &str) -> Result<(), String> {
    let layout = Layout::current();
    let folder = layout
        .folder()
        .map_err(text)?
        .ok_or("Open the Vault screen once to choose the vault folder.")?;
    let dek = if passphrase.is_empty() {
        hello_unlock(&layout, &folder)?
    } else {
        sweeploom_vault::unlock(&folder, passphrase).map_err(text)?
    };
    layout.save_folder(&folder).map_err(text)?;
    layout
        .save_session_with(seal().as_ref(), &folder, &dek, idle())
        .map_err(text)
}

fn run(request: &Request) -> Result<Finished, String> {
    let layout = Layout::current();
    let (folder, dek) = layout
        .load_session_with(seal().as_ref())
        .map_err(text)?
        .ok_or("The vault is locked.")?;
    let login = sweeploom_vault::login(&folder, &dek, &request.name).map_err(text)?;
    let _ = layout.touch();
    let finished = if request.copy {
        Finished::Copied(ClipHold::copy(&login.password, request.clip_s)?)
    } else {
        type_login(request, &login)?;
        Finished::Typed
    };
    if let Some(rule) = &request.remember {
        // A failed save must not turn a working fill into an error.
        let _ = sweeploom_vault::add_login_target(&folder, &dek, &request.name, rule);
    }
    Ok(finished)
}

fn type_login(request: &Request, login: &Login) -> Result<(), String> {
    let window = request.window.ok_or("There is no target window.")?;
    let steps = parse_sequence(login.sequence.as_deref().unwrap_or(DEFAULT_SEQUENCE))?;
    std::thread::sleep(request.settle);
    sweeploom_autofill::fill(FillRequest {
        window,
        pid: request.pid,
        title: request.title.clone(),
        username: Zeroizing::new(login.username.clone()),
        password: login.password.clone(),
        steps,
    })
    .map_err(text)
}
