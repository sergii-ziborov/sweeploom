//! Secret clipboard. The text is cleared after the hold time if it is still there.
//! Passkey private keys are never copied. The secret is not written into the note.
//! Vault tokens and Quick fill passwords share [`ClipHold`].

use std::time::{Duration, Instant};

use sweeploom_vault::Layout;
use zeroize::Zeroizing;

use super::VaultScreen;

/// Hold time of the screen's own copies until the Vault pages read `vault_clip_s` (package A3).
const SCREEN_SECS: u32 = 30;

/// A secret on the clipboard and the moment it should be cleared.
pub(crate) struct ClipHold {
    secret: Zeroizing<String>,
    until: Instant,
}

impl ClipHold {
    /// Put `text` on the clipboard and start a timer of `secs` seconds (`vault_clip_s`).
    pub(crate) fn copy(text: &str, secs: u32) -> Result<Self, String> {
        let mut board =
            arboard::Clipboard::new().map_err(|_| "Could not use the clipboard.".to_owned())?;
        set_secret(&mut board, text).map_err(|_| "Could not use the clipboard.".to_owned())?;
        Ok(Self {
            secret: Zeroizing::new(text.to_owned()),
            until: Instant::now() + Duration::from_secs(u64::from(secs)),
        })
    }

    /// True once the hold time is over.
    pub(crate) fn due(&self) -> bool {
        Instant::now() >= self.until
    }

    /// Time left before the clipboard is cleared.
    pub(crate) fn remaining(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// Clear the clipboard if it still holds this secret. False when it changed.
    pub(crate) fn release(self) -> bool {
        clear_if_same(&self.secret)
    }

    /// Clear the clipboard if it still holds this secret, and forget it.
    #[allow(dead_code)] // Frozen API (P0); package A3 calls it.
    pub(crate) fn clear(self) {
        let _ = self.release();
    }
}

/// First field when the row is a token. Passkey rows return none.
#[must_use]
pub(crate) fn token_name(row: &str) -> Option<&str> {
    let mut parts = row.split_whitespace();
    let name = parts.next()?;
    match parts.next() {
        Some("token") => Some(name),
        _ => None,
    }
}

pub(super) fn copy_token(screen: &mut VaultScreen, name: &str) {
    copy_with(screen, name, load_secret);
}

pub(super) fn copy_login(screen: &mut VaultScreen, name: &str) {
    copy_with(screen, name, load_password);
}

fn copy_with(
    screen: &mut VaultScreen,
    name: &str,
    load: fn(&str) -> Result<Zeroizing<String>, String>,
) {
    let secret = match load(name) {
        Ok(secret) => secret,
        Err(message) => {
            screen.error = Some(message);
            return;
        }
    };
    match ClipHold::copy(&secret, SCREEN_SECS) {
        Ok(hold) => {
            screen.clip = Some(hold);
            screen.error = None;
            screen.note = format!("Copied {name}. The clipboard clears in 30 seconds.");
        }
        Err(message) => screen.error = Some(message),
    }
}

pub(super) fn poll(screen: &mut VaultScreen) {
    if !screen.clip.as_ref().is_some_and(ClipHold::due) {
        return;
    }
    let Some(hold) = screen.clip.take() else {
        return;
    };
    screen.note = if hold.release() {
        "Clipboard cleared.".to_owned()
    } else {
        "Clipboard left unchanged.".to_owned()
    };
}

pub(super) fn discard(screen: &mut VaultScreen) {
    if let Some(hold) = screen.clip.take() {
        hold.release();
    }
}

fn load_secret(name: &str) -> Result<Zeroizing<String>, String> {
    let (folder, dek) = Layout::current()
        .load_session()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "vault is locked".to_owned())?;
    sweeploom_vault::token(&folder, &dek, name)
        .map(Zeroizing::new)
        .map_err(|error| error.to_string())
}

fn load_password(name: &str) -> Result<Zeroizing<String>, String> {
    let (folder, dek) = Layout::current()
        .load_session()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "vault is locked".to_owned())?;
    sweeploom_vault::login(&folder, &dek, name)
        .map(|login| login.password)
        .map_err(|error| error.to_string())
}

/// Put a secret on the clipboard, kept out of clipboard history and cloud sync.
#[cfg(windows)]
fn set_secret(board: &mut arboard::Clipboard, secret: &str) -> Result<(), arboard::Error> {
    use arboard::SetExtWindows;
    board
        .set()
        .exclude_from_history()
        .exclude_from_cloud()
        .exclude_from_monitoring()
        .text(secret)
}

/// Put a secret on the clipboard, kept out of third-party clipboard history.
#[cfg(target_os = "macos")]
fn set_secret(board: &mut arboard::Clipboard, secret: &str) -> Result<(), arboard::Error> {
    use arboard::SetExtApple;
    board.set().exclude_from_history().text(secret)
}

/// Put a secret on the clipboard.
#[cfg(not(any(windows, target_os = "macos")))]
fn set_secret(board: &mut arboard::Clipboard, secret: &str) -> Result<(), arboard::Error> {
    board.set_text(secret)
}

fn clear_if_same(secret: &str) -> bool {
    let Ok(mut board) = arboard::Clipboard::new() else {
        return false;
    };
    let Ok(current) = board.get_text() else {
        return false;
    };
    if !still_ours(&current, secret) {
        return false;
    }
    if board.set_text("").is_ok() && board.get_text().ok().as_deref() != Some(secret) {
        return true;
    }
    board.set_text(" ").is_ok()
}

fn still_ours(current: &str, secret: &str) -> bool {
    !secret.is_empty() && current == secret
}

#[cfg(test)]
mod tests {
    use super::{still_ours, token_name};

    #[test]
    fn copy_is_token_rows_only() {
        assert_eq!(token_name("openai  token"), Some("openai"));
        assert_eq!(token_name("site  passkey  example.com"), None);
        assert_eq!(token_name("login  login"), None);
        assert_eq!(token_name("token"), None);
    }

    #[test]
    fn clears_only_the_same_secret() {
        assert!(still_ours("gui-secret-value", "gui-secret-value"));
        assert!(!still_ours("someone-else", "gui-secret-value"));
        assert!(!still_ours("", ""));
    }
}
