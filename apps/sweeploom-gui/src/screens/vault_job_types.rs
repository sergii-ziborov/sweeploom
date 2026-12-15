//! The jobs of the Vault screen and what they produce.

use std::path::PathBuf;
use std::time::Duration;

use sweeploom_vault::{ImportRow, ItemDraft, ItemSummary, RowStatus, Saved};
use zeroize::Zeroizing;

use super::super::api::{Candidate, Fail, Probe, SessionState};
use crate::screens::vault_clip::ClipHold;

/// One piece of work.
pub(in crate::screens::vault) enum Job {
    /// Saved folder, probe, session and pins.
    Load,
    /// Open with the passphrase.
    Unlock {
        folder: PathBuf,
        pass: Zeroizing<String>,
        idle: Option<Duration>,
    },
    /// Create, open, and optionally set up Hello.
    Create {
        folder: PathBuf,
        pass: Zeroizing<String>,
        idle: Option<Duration>,
        hello: bool,
    },
    /// Open with Windows Hello.
    Hello {
        folder: PathBuf,
        idle: Option<Duration>,
    },
    /// Open with the Mac passkey.
    Prf {
        folder: PathBuf,
        idle: Option<Duration>,
    },
    /// Bind the Mac passkey.
    PrfBind,
    /// Ask whether Hello can be used here.
    HelloProbe,
    /// Set Hello up.
    HelloBind,
    /// Remove this PC's Hello slot.
    HelloRemove,
    /// Items without secrets.
    Summaries { old_days: u32 },
    /// One secret value to show.
    Reveal {
        name: String,
        field: String,
        secs: u32,
    },
    /// One secret value to the clipboard.
    Copy {
        name: String,
        field: String,
        label: String,
        secs: u32,
    },
    /// The TOTP seed of the selected item.
    Totp { name: String },
    /// Notes and creation time of the selected item.
    Detail { name: String },
    /// A stored secret for the edit form (the eye or Change was clicked).
    FormSecret { name: String, field: String },
    /// Save an item.
    Save { draft: Box<ItemDraft> },
    /// Favorite on or off.
    Favorite { name: String, on: bool },
    /// Move to the trash.
    Trash { name: String, title: String },
    /// Take out of the trash.
    Restore { name: String },
    /// Delete a trashed item for good.
    Purge { name: String },
    /// Delete trash older than 30 days.
    PurgeOld,
    /// Read, parse and classify a CSV file.
    Import { path: PathBuf },
    /// Write the classified rows.
    ImportRun { rows: Vec<ImportRow> },
    /// Change the passphrase.
    ChangePass {
        current: Zeroizing<String>,
        new: Zeroizing<String>,
        rotate: bool,
    },
    /// Pin rows.
    Pins,
    /// Files in the folder that may hold a vault.
    Candidates { folder: PathBuf },
    /// Store a pin.
    Pin {
        name: String,
        repo: PathBuf,
        paths: Vec<String>,
    },
    /// Fast-forward the pins.
    SyncPins,
    /// Restore a vault file after a test unlock.
    RestoreFrom {
        folder: PathBuf,
        file: PathBuf,
        pass: Zeroizing<String>,
    },
    /// Answer an MCP request (approve asks Windows Hello first where it can prompt).
    Decide { id: String, approve: bool },
}

impl Job {
    /// Set Hello up or remove it.
    pub(in crate::screens::vault) fn from_hello(on: bool) -> Self {
        if on {
            Self::HelloBind
        } else {
            Self::HelloRemove
        }
    }

    /// Opens the vault.
    pub(in crate::screens::vault) fn unlocks(&self) -> bool {
        matches!(
            self,
            Self::Unlock { .. } | Self::Create { .. } | Self::Hello { .. } | Self::Prf { .. }
        )
    }

    /// A short name for messages.
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Unlock { .. } | Self::Create { .. } | Self::Hello { .. } | Self::Prf { .. } => {
                "unlock"
            }
            Self::Save { .. } => "save",
            Self::Import { .. } | Self::ImportRun { .. } => "import",
            Self::ChangePass { .. } => "passphrase",
            Self::RestoreFrom { .. } => "restore",
            Self::HelloBind | Self::HelloRemove | Self::HelloProbe => "hello",
            Self::Decide { .. } => "decide",
            _ => "other",
        }
    }
}

/// What a job produced.
pub(in crate::screens::vault) enum Done {
    Loaded {
        folder: Option<PathBuf>,
        probe: Probe,
        session: Option<SessionState>,
        pins: Vec<String>,
        slot: bool,
        candidates: Vec<Candidate>,
        /// Format 1 file: the upgrade backups already in the folder.
        old: Option<Vec<PathBuf>>,
    },
    Candidates(Vec<Candidate>),
    Opened {
        created: bool,
        hello_failed: Option<Fail>,
    },
    Summaries(Vec<ItemSummary>),
    Revealed {
        name: String,
        field: String,
        value: Zeroizing<String>,
        secs: u32,
    },
    Copied {
        label: String,
        hold: ClipHold,
    },
    TotpSeed {
        name: String,
        seed: Zeroizing<String>,
    },
    Detail {
        name: String,
        notes: Zeroizing<String>,
        created_ms: i64,
    },
    FormSecret {
        name: String,
        field: String,
        value: Zeroizing<String>,
    },
    Saved(Saved),
    Trashed {
        name: String,
        title: String,
    },
    /// A change that only needs a fresh list and a line of text.
    Changed(&'static str),
    Purged(usize),
    ImportParsed {
        label: &'static str,
        rows: Vec<ImportRow>,
        statuses: Vec<RowStatus>,
    },
    Imported(usize),
    Rekeyed(bool),
    HelloSlot(bool),
    /// Hello facts: the key API works here, and what the approval verifier can do.
    HelloSupported {
        key: bool,
        verifier: sweeploom_oskit::hello::Verifier,
    },
    Pins(Vec<String>),
    Note(String),
    Restored,
    /// An MCP request was answered.
    Decided,
    Failed {
        label: &'static str,
        fail: Fail,
    },
}
