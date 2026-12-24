//! Session v2: the sealed key in `local_dir` (never roams), written once at unlock; a
//! secret-free touch file records use; every reader checks the idle limit. Owner: A1.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::Result;
use crate::files;
use crate::seal::SessionSeal;
use crate::session::Layout;
use crate::store::Dek;

#[path = "session_files.rs"]
mod wire;

use wire::{DEFAULT_IDLE_S, TOUCH_EVERY_MS, Touch};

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
    /// Per-PC files that must not roam: `%LOCALAPPDATA%\sweeploom` on Windows when the
    /// layout is the default one; the layout's own directory otherwise (and in tests).
    #[must_use]
    pub fn local_dir(&self) -> PathBuf {
        #[cfg(windows)]
        if self.root == sweeploom_platform::UserLocations::current().app_data
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
        {
            return PathBuf::from(local).join("sweeploom");
        }
        self.root.clone()
    }

    pub(crate) fn session_file(&self) -> PathBuf {
        self.local_dir().join("vault-session.json")
    }

    fn touch_file(&self) -> PathBuf {
        self.local_dir().join("vault-session.touch")
    }

    /// Where builds before session v2 kept the key (roaming app data).
    pub(crate) fn roaming_session_file(&self) -> PathBuf {
        self.root.join("vault-session.json")
    }

    /// Write the sealed session once, at unlock. `idle: None` never expires.
    pub fn save_session_with(
        &self,
        seal: &dyn SessionSeal,
        folder: &Path,
        dek: &Dek,
        idle: Option<Duration>,
    ) -> Result<()> {
        let idle_s = idle.map_or(0, |limit| {
            u32::try_from(limit.as_secs()).unwrap_or(u32::MAX)
        });
        self.save_at(seal, folder, dek, idle_s, files::now_ms())
    }

    fn save_at(
        &self,
        seal: &dyn SessionSeal,
        folder: &Path,
        dek: &Dek,
        idle_s: u32,
        unlocked_ms: i64,
    ) -> Result<()> {
        let session = wire::new_session(seal, folder, dek.as_bytes(), idle_s, unlocked_ms)?;
        files::remove_quiet(&self.touch_file())?;
        wire::write_json(&self.session_file(), &session)?;
        if self.roaming_session_file() != self.session_file() {
            files::remove_quiet(&self.roaming_session_file())?;
        }
        Ok(())
    }

    /// The unlocked folder and key, after the idle check. Expired sessions are cleared.
    pub fn load_session_with(&self, seal: &dyn SessionSeal) -> Result<Option<(PathBuf, Dek)>> {
        self.load_at(seal, files::now_ms())
    }

    pub(crate) fn load_at(
        &self,
        seal: &dyn SessionSeal,
        now_ms: i64,
    ) -> Result<Option<(PathBuf, Dek)>> {
        self.move_v1(seal, now_ms)?;
        let Some(session) = wire::read_v2(&self.session_file())? else {
            return Ok(None);
        };
        let last = self.last_used(&session.session_id, session.unlocked_ms)?;
        if wire::expired(session.idle_s, last, now_ms) {
            self.clear_session()?;
            return Ok(None);
        }
        Ok(wire::open(seal, &session).map(|dek| (PathBuf::from(&session.folder), dek)))
    }

    /// A version 1 file (roaming, or here): expire it by age, or move it to v2 here.
    fn move_v1(&self, seal: &dyn SessionSeal, now_ms: i64) -> Result<()> {
        let mut paths = vec![self.roaming_session_file()];
        if self.session_file() != paths[0] {
            paths.push(self.session_file());
        }
        for path in paths {
            if !wire::is_v1(&path) {
                continue;
            }
            match wire::read_v1(&path) {
                Some((folder, dek, mtime)) if !wire::expired(DEFAULT_IDLE_S, mtime, now_ms) => {
                    self.save_at(seal, &folder, &dek, DEFAULT_IDLE_S, mtime)?;
                }
                _ => {}
            }
            if path != self.session_file() || wire::is_v1(&path) {
                files::remove_quiet(&path)?;
            }
        }
        Ok(())
    }

    fn last_used(&self, session_id: &str, unlocked_ms: i64) -> Result<i64> {
        Ok(wire::read_touch(&self.touch_file())?
            .filter(|touch| touch.session_id == session_id)
            .map_or(unlocked_ms, |touch| touch.last_used_ms))
    }

    /// Record use in the secret-free touch file (at most once a minute, only while unlocked).
    pub fn touch(&self) -> Result<()> {
        self.touch_at(files::now_ms(), || {})
    }

    /// [`touch`](Self::touch) with a clock and a hook between the check and the write (tests).
    pub(crate) fn touch_at(&self, now_ms: i64, between: impl FnOnce()) -> Result<()> {
        let Some(session) = wire::read_v2(&self.session_file())? else {
            return Ok(());
        };
        let fresh = wire::read_touch(&self.touch_file())?.is_some_and(|touch| {
            touch.session_id == session.session_id
                && touch.last_used_ms <= now_ms
                && now_ms - touch.last_used_ms < TOUCH_EVERY_MS
        });
        if fresh {
            return Ok(());
        }
        between();
        wire::write_json(
            &self.touch_file(),
            &Touch {
                session_id: session.session_id,
                last_used_ms: now_ms,
            },
        )
    }

    /// Unlock time, last use and idle limit.
    pub fn session_info(&self) -> Result<Option<SessionInfo>> {
        let Some(session) = wire::read_v2(&self.session_file())? else {
            return Ok(None);
        };
        let last_used_ms = self.last_used(&session.session_id, session.unlocked_ms)?;
        Ok(Some(SessionInfo {
            last_used_ms,
            unlocked_ms: session.unlocked_ms,
            idle_s: session.idle_s,
        }))
    }

    /// Lock: the session file first, then the touch file, then any version 1 file.
    pub fn clear_session(&self) -> Result<()> {
        files::remove_quiet(&self.session_file())?;
        files::remove_quiet(&self.touch_file())?;
        files::remove_quiet(&self.roaming_session_file())
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
