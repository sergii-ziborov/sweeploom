//! Unlocked session lives in app data, not in the vault folder.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use sweeploom_platform::UserLocations;

static APP_DATA: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Tests point the vault at a temporary directory without touching the process environment.
pub fn set_app_data_override(path: Option<PathBuf>) {
    *APP_DATA.lock().unwrap_or_else(PoisonError::into_inner) = path;
}

use crate::Result;
use crate::files;
use crate::seal::{PlainSeal, SessionSeal};
use crate::store::Dek;

static DEFAULT_SEAL: std::sync::OnceLock<Box<dyn SessionSeal>> = std::sync::OnceLock::new();

/// Register the seal this process writes and reads sessions with (DPAPI on Windows), so
/// every reader that uses the default ([`Layout::load_session`], the pins writers) agrees
/// with the GUI and CLI and never re-saves a session unsealed. The first call wins.
pub fn set_default_seal(seal: Box<dyn SessionSeal>) {
    let _ = DEFAULT_SEAL.set(seal);
}

/// The registered seal, or [`PlainSeal`] when none was registered.
#[must_use]
pub fn default_seal() -> &'static dyn SessionSeal {
    DEFAULT_SEAL.get().map_or(&PlainSeal, AsRef::as_ref)
}

/// Paths for the folder pointer, the session key, and pending approvals.
pub struct Layout {
    /// App data directory.
    pub root: PathBuf,
}

impl Layout {
    /// `SWEEPLOOM_APP_DATA`, or the current user's SweepLoom data directory.
    #[must_use]
    pub fn current() -> Self {
        if let Some(path) = APP_DATA
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Self { root: path };
        }
        let root = std::env::var_os("SWEEPLOOM_APP_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| UserLocations::current().app_data);
        Self { root }
    }

    /// Saved vault folder.
    pub fn folder(&self) -> Result<Option<PathBuf>> {
        let path = self.root.join("vault-folder");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(path)?;
        let folder = text.trim();
        if folder.is_empty() {
            Ok(None)
        } else {
            Ok(Some(PathBuf::from(folder)))
        }
    }

    /// Remember which folder this machine opens.
    pub fn save_folder(&self, folder: &Path) -> Result<()> {
        let mut bytes = folder.to_string_lossy().into_owned().into_bytes();
        bytes.push(b'\n');
        files::replace(&self.root.join("vault-folder"), &bytes)
    }

    /// Write the session with the default seal ([`default_seal`]) and the default idle limit
    /// (30 minutes). GUI and CLI use [`save_session_with`](Self::save_session_with).
    pub fn save_session(&self, folder: &Path, dek: &Dek) -> Result<()> {
        self.save_session_with(
            default_seal(),
            folder,
            dek,
            Some(std::time::Duration::from_secs(30 * 60)),
        )
    }

    /// The unlocked session, read with the default seal ([`default_seal`]), after the idle
    /// check.
    pub fn load_session(&self) -> Result<Option<(PathBuf, Dek)>> {
        self.load_session_with(default_seal())
    }

    /// Directory of approval requests.
    #[must_use]
    pub fn pending_dir(&self) -> PathBuf {
        self.root.join("vault-pending")
    }
}
