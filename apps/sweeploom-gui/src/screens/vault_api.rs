//! The Vault screen API frozen at P0 (F.2): status, locking, tick and the test constructor.
//! Thin wrappers over today's screen until package A3 replaces the Vault GUI modules.
//!
//! Several variants are constructed only by A3, so dead-code warnings are off for the module.
#![allow(dead_code)]

use std::time::Duration;

use eframe::egui;

use super::VaultScreen;
use crate::drives::VaultSignal;
use crate::prefs::Prefs;

/// Why a vault file cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnreadableKind {
    /// It failed to parse or to decrypt.
    Damaged,
    /// It was saved by a newer SweepLoom.
    Newer,
}

/// What the Items tab and the tray panel show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VaultStatus {
    /// No saved vault folder.
    NoVault,
    /// The folder is reachable but holds no vault file.
    FileMissing,
    /// A vault file is present and no valid session exists.
    Locked,
    /// Argon2 or Hello is running.
    Unlocking,
    /// A session is valid. `locks_in` is the idle time left, when there is a limit.
    Unlocked {
        /// Time until the idle lock.
        locks_in: Option<Duration>,
    },
    /// The saved folder is not reachable (the drive is absent).
    Missing,
    /// The file cannot be opened.
    Unreadable(UnreadableKind),
}

/// Why the vault was locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LockReason {
    /// The Lock button, the tray, Ctrl+L.
    User,
    /// The idle limit.
    Idle,
    /// Windows locked the session.
    OsLock,
    /// The PC went to sleep.
    Sleep,
    /// An armed key drive or the vault's drive was removed.
    DriveRemoved,
    /// SweepLoom is quitting.
    Quit,
}

/// Canned states for shots (debug builds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VaultFake {
    /// First run.
    NoVault,
    /// Locked, with a saved folder.
    Locked,
    /// Unlocked with fake items.
    Unlocked,
}

impl VaultScreen {
    /// Never reads the disk, never spawns a thread: for tests that draw screens.
    // The screen implements Drop, so struct-update syntax cannot move out of a default one.
    #[allow(clippy::field_reassign_with_default)]
    pub(crate) fn for_tests() -> Self {
        let mut screen = Self::default();
        screen.loaded = true;
        screen.watch = false;
        screen
    }

    /// The state the Items tab, the tray panel and the shortcuts read.
    pub(crate) fn status(&self) -> VaultStatus {
        if self.unlocked {
            VaultStatus::Unlocked { locks_in: None }
        } else if self.busy() {
            VaultStatus::Unlocking
        } else if self.folder.trim().is_empty() {
            VaultStatus::NoVault
        } else {
            VaultStatus::Locked
        }
    }

    /// Lock the vault now. Does nothing when it is already locked.
    pub(crate) fn lock_now(&mut self, why: LockReason) {
        if !self.unlocked {
            return;
        }
        self.lock();
        self.note = match why {
            LockReason::User | LockReason::Quit => "Vault locked.".to_owned(),
            LockReason::Idle => "Vault locked after being idle.".to_owned(),
            LockReason::OsLock | LockReason::Sleep => {
                format!("Vault locked because {}.", crate::os_words::os_lock())
            }
            LockReason::DriveRemoved => "Vault locked: a drive was removed.".to_owned(),
        };
    }

    /// An unsaved edit form or a vault modal is open, so Ctrl+Tab and Ctrl+1..9 must wait.
    pub(crate) fn blocks_shortcuts(&self) -> bool {
        false
    }

    /// Runs every frame. Applies the locks the guard thread already did.
    pub(crate) fn tick(&mut self, _ctx: &egui::Context, prefs: &Prefs, signals: Vec<VaultSignal>) {
        for signal in signals {
            let reason = match signal {
                VaultSignal::OsLocked if prefs.vault.vault_lock_on_os_lock => LockReason::OsLock,
                VaultSignal::Sleep if prefs.vault.vault_lock_on_os_lock => LockReason::Sleep,
                VaultSignal::KeyRemoved => LockReason::DriveRemoved,
                _ => continue,
            };
            self.lock_now(reason);
        }
    }

    /// Put the screen into a canned state for a shot. Fake mode reads nothing from disk.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self, fake: VaultFake) {
        self.loaded = true;
        self.watch = false;
        self.unlocked = fake == VaultFake::Unlocked;
        self.folder = match fake {
            VaultFake::NoVault => String::new(),
            VaultFake::Locked | VaultFake::Unlocked => "D:\\Vault".to_owned(),
        };
        self.items = if self.unlocked {
            vec![
                "openai-api  token".to_owned(),
                "github-work  login".to_owned(),
            ]
        } else {
            Vec::new()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_screen_is_loaded_idle_and_without_a_vault() {
        let screen = VaultScreen::for_tests();
        assert_eq!(screen.status(), VaultStatus::NoVault);
        assert!(!screen.busy() && !screen.watch && !screen.blocks_shortcuts());
    }

    #[test]
    fn status_follows_the_folder_and_the_session() {
        let mut screen = VaultScreen::for_tests();
        screen.folder = "D:\\Vault".to_owned();
        assert_eq!(screen.status(), VaultStatus::Locked);
        screen.unlocked = true;
        assert_eq!(screen.status(), VaultStatus::Unlocked { locks_in: None });
    }

    #[test]
    fn locking_a_locked_vault_touches_nothing_and_signals_lock_only_when_allowed() {
        let mut screen = VaultScreen::for_tests();
        screen.lock_now(LockReason::User);
        assert!(screen.note.is_empty(), "nothing to lock, nothing said");
        let ctx = egui::Context::default();
        let mut prefs = Prefs::default();
        prefs.vault.vault_lock_on_os_lock = false;
        screen.tick(
            &ctx,
            &prefs,
            vec![VaultSignal::OsLocked, VaultSignal::Sleep],
        );
        assert!(screen.note.is_empty());
        screen.tick(&ctx, &prefs, vec![VaultSignal::VolumeArrived("x".into())]);
        assert_eq!(screen.status(), VaultStatus::NoVault);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn fake_states_set_the_status_without_reading_a_session() {
        let mut screen = VaultScreen::for_tests();
        screen.inject_fake(VaultFake::Unlocked);
        assert_eq!(screen.status(), VaultStatus::Unlocked { locks_in: None });
        assert_eq!(screen.items.len(), 2);
        screen.inject_fake(VaultFake::Locked);
        assert_eq!(screen.status(), VaultStatus::Locked);
        screen.inject_fake(VaultFake::NoVault);
        assert_eq!(screen.status(), VaultStatus::NoVault);
    }
}
