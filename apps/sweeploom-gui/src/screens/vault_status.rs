//! The Vault screen's small types: status, lock reasons, fake states, the item data, the settings it
//! reads and the Hello facts.

use std::collections::HashMap;
use std::time::Duration;

use sweeploom_vault::ItemSummary;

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
    /// The first local folder and session read has not finished.
    Loading,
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

/// Canned states for shots (debug builds). Fake mode reads nothing from disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) enum VaultFake {
    /// First run.
    NoVault,
    /// Locked, with a saved folder.
    Locked,
    /// Unlocked with the fake items; GitHub is selected and its one-time code shows.
    Unlocked,
    /// Unlocked with Windows Hello set up on this PC (Settings > Vault shot).
    Hello,
    /// The weak Router admin password revealed.
    Reveal,
    /// GitHub in the edit form with the generator open.
    Edit,
    /// The Needs attention filter.
    Attention,
    /// An item was just moved to the Trash: the Undo toast shows.
    Toast,
    /// The import preview with New, Duplicate and Invalid rows.
    Import,
    /// An MCP approval waiting, Review expanded.
    Approval,
    /// Unlocked with no items.
    Empty,
    /// The folder is there and the file is not, with two stale temp files.
    FileMissing,
    /// The folder's drive is absent.
    Missing,
    /// Unreadable: damaged.
    Damaged,
}

/// The item list and what the person picked.
#[derive(Default)]
pub(crate) struct Data {
    /// Items without secrets.
    pub summaries: Vec<ItemSummary>,
    /// A summaries job is running (first load).
    pub loading: bool,
    /// The summaries arrived at least once in this session.
    pub ready: bool,
    /// Name of the selected item.
    pub selected: Option<String>,
    /// Last use per item name, for the "Recently used" sort.
    pub usage: HashMap<String, i64>,
}

/// The Vault settings the screen reads each frame (prefs.vault).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cfg {
    /// Warn about passwords older than this many days; 0 = never.
    pub old_days: u32,
    /// Seconds a copied secret stays on the clipboard.
    pub clip_s: u32,
    /// Seconds a revealed secret stays on screen.
    pub reveal_s: u32,
    /// Idle limit; None = never.
    pub idle: Option<Duration>,
    /// Hide the window from screen capture while a secret is shown.
    pub capture: bool,
}

impl Cfg {
    /// Read the settings.
    pub(super) fn from_prefs(prefs: &crate::prefs::VaultPrefs) -> Self {
        Self {
            old_days: prefs.vault_old_days,
            clip_s: prefs.vault_clip_s,
            reveal_s: prefs.vault_reveal_s,
            idle: (prefs.vault_idle_min > 0)
                .then(|| Duration::from_secs(u64::from(prefs.vault_idle_min) * 60)),
            capture: prefs.vault_capture_guard,
        }
    }
}

impl Default for Cfg {
    fn default() -> Self {
        Self::from_prefs(&crate::prefs::VaultPrefs::default())
    }
}

/// Hello facts of this PC.
#[derive(Default)]
pub(super) struct HelloState {
    /// `hello::supported()`, evaluated once on a worker.
    pub supported: Option<bool>,
    /// `hello::verifier()`, the check an MCP approval makes, evaluated with `supported`.
    pub verifier: Option<sweeploom_oskit::hello::Verifier>,
    /// This PC has a slot for the vault in the saved folder.
    pub slot: bool,
    /// A set-up message to show once.
    pub notice: Option<String>,
    /// The slot is stale (Hello was reset): drop it on the next unlock.
    pub stale: bool,
    /// The Hello capability check was started.
    pub probed: bool,
}

/// A modal of the Vault that is not the import preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialog {
    /// Change passphrase.
    Passphrase,
    /// Delete a trashed item for good.
    Purge,
    /// Create a vault in a folder that has backups of one.
    CreateAnyway,
}
