//! The preferences Drive Sync reads every frame, and the real vault file lookup.

use std::path::PathBuf;

use crate::prefs::Prefs;

/// Preferences the drives read every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Opts {
    pub(super) auto: bool,
    pub(super) low_priority: bool,
    pub(super) keep_days: u32,
    pub(super) master: bool,
    pub(super) test_mode: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self::of(&Prefs::default())
    }
}

impl Opts {
    pub(super) fn of(prefs: &Prefs) -> Self {
        let vault = &prefs.vault;
        Self {
            auto: vault.drives_auto,
            low_priority: vault.drives_low_priority,
            keep_days: vault.drives_keep_days,
            master: vault.lock_master,
            test_mode: vault.lock_test_mode,
        }
    }
}

/// The vault file of the saved vault folder, if there is one.
pub(super) fn real_vault_file() -> Option<PathBuf> {
    let folder = sweeploom_vault::Layout::current().folder().ok().flatten()?;
    Some(sweeploom_vault::vault_file(&folder))
}
