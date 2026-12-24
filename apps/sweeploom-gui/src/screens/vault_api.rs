//! The seam between the Vault screen and the vault crate. Workers call a [`VaultApi`]; the real one
//! reads the session file on every call (so a lock by the guard thread, the idle limit or the CLI
//! always wins), and tests and shots use the in-memory one in `vault_fake`.
//!
//! No call here puts a secret into an error: failures become a [`Fail`] with a fixed sentence.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use sweeploom_oskit::hello::{HelloError, Verifier};
use sweeploom_vault::{
    Dek, Error, ImportRow, Item, ItemDraft, ItemSummary, KdfParams, Layout, RowStatus, Saved,
    SessionSeal,
};
use zeroize::Zeroizing;

#[path = "vault_api_real.rs"]
mod real;
#[path = "vault_api_types.rs"]
mod types;

pub(crate) use real::RealApi;
pub(crate) use types::{Binding, Candidate, Fail, FailKind, PendingRow, Probe, Res, SessionState};

/// Windows Hello, behind a trait so no test opens the prompt (I.2).
pub(crate) trait HelloApi: Send + Sync {
    /// `KeyCredentialManager::IsSupportedAsync()`. Blocks.
    fn supported(&self) -> bool;
    /// Create the key.
    fn create(&self, key: &str) -> Result<(), HelloError>;
    /// Sign `challenge`; the prompt shows.
    fn sign(&self, key: &str, challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError>;
    /// Delete the key.
    fn delete(&self, key: &str) -> Result<(), HelloError>;
    /// Ask the person to confirm `message` with Hello (`UserConsentVerifier`); the prompt shows.
    /// `Unsupported` means there is no Hello here and a click must do; any other error refuses.
    fn verify(&self, _message: &str) -> Result<bool, HelloError> {
        Err(HelloError::Unsupported)
    }
    /// The state [`verify`](Self::verify) checks first, without a prompt. Blocks.
    fn verifier(&self) -> Verifier {
        Verifier::Absent
    }
}

/// Everything the Vault screen asks of the vault, in the unlocked session when one is needed.
pub(crate) trait VaultApi: Send + Sync {
    /// The folder remembered on this PC.
    fn saved_folder(&self) -> Option<PathBuf>;
    /// What the folder holds.
    fn probe(&self, folder: &Path) -> Probe;
    /// The valid session, after the idle check.
    fn session(&self) -> Res<Option<SessionState>>;
    /// Create a vault and open it.
    fn create(&self, folder: &Path, pass: &str, idle: Option<Duration>) -> Res<()>;
    /// Open a vault with the passphrase.
    fn unlock(&self, folder: &Path, pass: &str, idle: Option<Duration>) -> Res<()>;
    /// Delete the session files.
    fn lock(&self);
    /// Record use (rate limited by the crate).
    fn touch(&self);
    /// Start a new session with the same key and a new auto-lock limit, so a tighter
    /// setting applies now rather than at the next unlock. Nothing when locked.
    fn renew_idle(&self, idle: Option<Duration>) -> Res<()> {
        let _ = idle;
        Ok(())
    }
    /// Items without secrets.
    fn summaries(&self, now_ms: i64, old_days: u32) -> Res<Vec<ItemSummary>>;
    /// One full item.
    fn item(&self, name: &str) -> Res<Item>;
    /// One secret value.
    fn secret(&self, name: &str, field: &str) -> Res<Zeroizing<String>>;
    /// Create or change an item.
    fn save(&self, draft: &ItemDraft, now_ms: i64) -> Res<Saved>;
    /// Favorite on or off.
    fn set_favorite(&self, name: &str, on: bool) -> Res<()>;
    /// Move to the trash.
    fn trash(&self, name: &str, now_ms: i64) -> Res<()>;
    /// Take out of the trash.
    fn restore(&self, name: &str) -> Res<()>;
    /// Delete a trashed item for good.
    fn purge(&self, name: &str) -> Res<()>;
    /// Delete trash older than the cut-off.
    fn purge_old(&self, older_than_ms: i64) -> Res<usize>;
    /// Classify import rows against the vault.
    fn classify(&self, _rows: &[ImportRow]) -> Res<Vec<RowStatus>> {
        Err(Fail::other("Import is not available."))
    }
    /// Write import rows.
    fn import(&self, _rows: Vec<ImportRow>, _now_ms: i64) -> Res<usize> {
        Err(Fail::other("Import is not available."))
    }
    /// The passphrase is the vault's current one (the change-passphrase dialog asks first).
    fn check_pass(&self, _pass: &str) -> Res<()> {
        Ok(())
    }
    /// Remember `folder` as the vault folder of this PC.
    fn use_folder(&self, _folder: &Path) -> Res<()> {
        Ok(())
    }
    /// New passphrase; `true` when the data key was replaced too.
    fn change_passphrase(&self, _new: &str, _rotate: bool) -> Res<bool> {
        Err(Fail::other("Changing the passphrase is not available."))
    }
    /// Pin rows, `name  repo  paths`.
    fn pins(&self) -> Res<Vec<String>> {
        Ok(Vec::new())
    }
    /// Store a pin.
    fn pin(&self, _name: &str, _repo: &Path, _paths: &[String]) -> Res<()> {
        Err(Fail::other("Pins are not available."))
    }
    /// Fast-forward every pin. The text is the report.
    fn sync_pins(&self) -> Res<String> {
        Ok("Nothing to sync.".to_owned())
    }
    /// MCP requests waiting for a person, from the control pipe.
    fn pending(&self) -> Vec<PendingRow> {
        Vec::new()
    }
    /// Approve or deny a request. Approve asks Windows Hello first where Hello can prompt.
    fn decide(&self, _id: &str, _approve: bool) -> Res<()> {
        Ok(())
    }
    /// Why MCP requests cannot reach this app (the control pipe did not start).
    fn control_warning(&self) -> Option<String> {
        None
    }
    /// Files that may hold a vault, for the `FileMissing` and `Unreadable` cards.
    fn candidates(&self, _folder: &Path) -> Vec<Candidate> {
        Vec::new()
    }
    /// Test-unlock `file` with the passphrase, then make it the vault file.
    fn restore_from(&self, _folder: &Path, _file: &Path, _pass: &str) -> Res<()> {
        Err(Fail::other("Restoring is not available."))
    }
    /// Windows Hello can be used on this PC (cached by the screen).
    fn hello_supported(&self) -> bool {
        false
    }
    /// What the Hello check of an MCP approval can do here (cached by the screen for the card).
    fn hello_verifier(&self) -> Verifier {
        Verifier::Absent
    }
    /// This PC has a Hello slot for the vault in `folder`.
    fn hello_slot(&self, _folder: &Path) -> bool {
        false
    }
    /// Set Hello up for this PC (session must be open).
    fn hello_bind(&self) -> Res<()> {
        Err(Fail::other("Windows Hello is not available."))
    }
    /// Open the vault with Hello.
    fn hello_unlock(&self, _folder: &Path, _idle: Option<Duration>) -> Res<()> {
        Err(Fail::other("Windows Hello is not available."))
    }
    /// Remove this PC's Hello slot.
    fn hello_remove(&self) -> Res<()> {
        Ok(())
    }
    /// Touch ID or passkey unlock (macOS).
    fn prf_unlock(&self, _folder: &Path, _idle: Option<Duration>) -> Res<()> {
        Err(Fail::other("Passkey unlock is not available."))
    }
    /// Bind the passkey that opens this vault (macOS).
    fn prf_bind(&self) -> Res<()> {
        Err(Fail::other("Passkey unlock is not available."))
    }
}

/// A vault that is not there: every call fails or answers nothing. For `VaultScreen::for_tests`,
/// which must never read the disk.
pub(crate) struct NoApi;

impl NoApi {
    fn gone<T>() -> Res<T> {
        Err(Fail::of(FailKind::Locked, "The vault is locked."))
    }
}

impl VaultApi for NoApi {
    fn saved_folder(&self) -> Option<PathBuf> {
        None
    }
    fn probe(&self, _folder: &Path) -> Probe {
        Probe::Missing
    }
    fn session(&self) -> Res<Option<SessionState>> {
        Ok(None)
    }
    fn create(&self, _: &Path, _: &str, _: Option<Duration>) -> Res<()> {
        Self::gone()
    }
    fn unlock(&self, _: &Path, _: &str, _: Option<Duration>) -> Res<()> {
        Self::gone()
    }
    fn lock(&self) {}
    fn touch(&self) {}
    fn summaries(&self, _: i64, _: u32) -> Res<Vec<ItemSummary>> {
        Self::gone()
    }
    fn item(&self, _: &str) -> Res<Item> {
        Self::gone()
    }
    fn secret(&self, _: &str, _: &str) -> Res<Zeroizing<String>> {
        Self::gone()
    }
    fn save(&self, _: &ItemDraft, _: i64) -> Res<Saved> {
        Self::gone()
    }
    fn set_favorite(&self, _: &str, _: bool) -> Res<()> {
        Self::gone()
    }
    fn trash(&self, _: &str, _: i64) -> Res<()> {
        Self::gone()
    }
    fn restore(&self, _: &str) -> Res<()> {
        Self::gone()
    }
    fn purge(&self, _: &str) -> Res<()> {
        Self::gone()
    }
    fn purge_old(&self, _: i64) -> Res<usize> {
        Self::gone()
    }
}

/// The key derivation people get.
#[must_use]
pub(crate) const fn params() -> KdfParams {
    KdfParams::PRODUCTION
}

/// Seal and folder: the two things `save_session_with` needs.
pub(super) fn save_session(
    seal: &dyn SessionSeal,
    folder: &Path,
    dek: &Dek,
    idle: Option<Duration>,
) -> Result<(), Error> {
    let layout = Layout::current();
    layout.save_folder(folder)?;
    layout.save_session_with(seal, folder, dek, idle)
}
