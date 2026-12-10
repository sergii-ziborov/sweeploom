//! Session v2 entry points: sealed key, idle limit, touch file. Owner: A1.
//!
//! **Stub.** `local_dir` is real; the rest answers "not built yet" or "nothing", and none of it
//! touches the existing roaming session file that today's code uses.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::seal::SessionSeal;
use crate::session::Layout;
use crate::store::Dek;
use crate::{Error, Result};

/// What the session files say, without the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    /// When the vault was unlocked, unix milliseconds.
    pub unlocked_ms: i64,
    /// When it was last used, unix milliseconds.
    pub last_used_ms: i64,
    /// Idle limit in seconds; 0 means never.
    pub idle_s: u32,
}

impl Layout {
    /// Per-PC files that must not roam: `%LOCALAPPDATA%\sweeploom` on Windows, the app data
    /// directory elsewhere (and when a test overrides it).
    #[must_use]
    pub fn local_dir(&self) -> PathBuf {
        #[cfg(windows)]
        if std::env::var_os("SWEEPLOOM_APP_DATA").is_none()
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
        {
            return PathBuf::from(local).join("sweeploom");
        }
        self.root.clone()
    }

    /// Write the sealed session once, at unlock.
    pub fn save_session_with(
        &self,
        _seal: &dyn SessionSeal,
        _folder: &Path,
        _dek: &Dek,
        _idle: Option<Duration>,
    ) -> Result<()> {
        Err(Error::Bad("not built yet".to_owned()))
    }

    /// The unlocked folder and key, after the idle check.
    pub fn load_session_with(&self, _seal: &dyn SessionSeal) -> Result<Option<(PathBuf, Dek)>> {
        Ok(None)
    }

    /// Record use in the secret-free touch file.
    pub fn touch(&self) -> Result<()> {
        Ok(())
    }

    /// Unlock time, last use and idle limit.
    pub fn session_info(&self) -> Result<Option<SessionInfo>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_dir_follows_the_app_data_override_in_tests() {
        let layout = Layout {
            root: PathBuf::from("override-dir"),
        };
        if std::env::var_os("SWEEPLOOM_APP_DATA").is_some() || !cfg!(windows) {
            assert_eq!(layout.local_dir(), PathBuf::from("override-dir"));
        }
        assert!(layout.touch().is_ok());
        assert!(layout.session_info().unwrap().is_none());
    }
}
