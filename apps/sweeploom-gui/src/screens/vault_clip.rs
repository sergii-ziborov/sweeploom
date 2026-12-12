//! Secret clipboard. The text is cleared after the hold time if it is still there. Passkey private
//! keys are never copied, and the secret is never written into a note or a toast. The Vault and
//! Quick fill share [`ClipHold`]; the hold time comes from `vault_clip_s`.

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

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
    #[allow(dead_code)] // Frozen API (P0): Quick fill and the Vault call `release`.
    pub(crate) fn clear(self) {
        let _ = self.release();
    }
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
    use super::still_ours;

    #[test]
    fn clears_only_the_same_secret() {
        assert!(still_ours("gui-secret-value", "gui-secret-value"));
        assert!(!still_ours("someone-else", "gui-secret-value"));
        assert!(!still_ours("", ""));
    }
}
