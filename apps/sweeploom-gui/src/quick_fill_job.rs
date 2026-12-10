//! Quick fill worker threads. The password is read, typed or copied here and
//! nowhere else. Results come back over a channel and wake the UI.

use std::time::Duration;

use crossbeam_channel::{Receiver, bounded};
use eframe::egui;
use sweeploom_autofill::{DEFAULT_SEQUENCE, FillRequest, parse_sequence};
use sweeploom_vault::{Layout, Login};
use zeroize::Zeroizing;

use crate::screens::ClipHold;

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

fn unlock(passphrase: &str) -> Result<(), String> {
    let layout = Layout::current();
    let folder = layout
        .folder()
        .map_err(text)?
        .ok_or("Open the Vault screen once to choose the vault folder.")?;
    let dek = sweeploom_vault::unlock(&folder, passphrase).map_err(text)?;
    layout.save_folder(&folder).map_err(text)?;
    layout.save_session(&folder, &dek).map_err(text)
}

fn run(request: &Request) -> Result<Finished, String> {
    let (folder, dek) = Layout::current()
        .load_session()
        .map_err(text)?
        .ok_or("The vault is locked.")?;
    let login = sweeploom_vault::login(&folder, &dek, &request.name).map_err(text)?;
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
