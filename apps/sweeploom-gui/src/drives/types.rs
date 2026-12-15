//! The data the rest of the GUI sees: drive ids, rows, fake rows and vault signals (Vault P0, frozen).

use sweeploom_drivesync::ReviewReason;

/// A drive's id in `drive-sync.json`, such as `d-5f2c41d0`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DriveId(pub String);

/// What a drive shows in lists, the tray panel and the status slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DriveRow {
    /// Id.
    pub id: DriveId,
    /// Name.
    pub name: String,
    /// Drive letter, display only.
    pub letter: Option<char>,
    /// The drive is connected.
    pub present: bool,
    /// Present and surely the configured drive (marker, or serial confirmed by the person):
    /// the only state in which Preview or Run may touch it.
    pub sure: bool,
    /// What it is doing.
    pub state: RowState,
    /// Armed to lock this PC when removed.
    pub armed: bool,
    /// Needs attention (review, failure).
    pub attention: bool,
    /// The drive is present but a person must say yes before anything is written to it.
    pub ask: Option<Ask>,
}

/// Why a present drive needs a yes before jobs run on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// The serial number matches but the drive has no SweepLoom mark.
    MarkerMissing,
    /// The mark matches but the serial number is different: a copy of the drive.
    SerialChanged,
}

/// What a drive is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowState {
    /// Not connected.
    Absent,
    /// Connected; waiting for Windows to settle.
    Settling,
    /// Locked (BitLocker, or the PC is locked).
    Locked,
    /// Connected and nothing running.
    Idle {
        /// Last finished run.
        last: Option<std::time::SystemTime>,
    },
    /// Queued behind another job or a locked screen.
    Queued,
    /// Running.
    Running {
        /// Percent done.
        pct: u8,
    },
    /// A plan waits for a person.
    NeedsReview,
    /// The last run failed.
    Failed,
}

/// Fake rows for shots and tests (debug builds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FakeDrive {
    /// The row to show.
    pub row: DriveRow,
}

/// Sent after the guard thread has already deleted the session files; the GUI only clears memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VaultSignal {
    /// Windows locked the session.
    OsLocked,
    /// The PC is going to sleep.
    Sleep,
    /// A volume arrived (its GUID path).
    VolumeArrived(String),
    /// A volume was removed (its GUID path).
    VolumeRemoved(String),
    /// An armed key drive was removed.
    KeyRemoved,
}

/// What the status slot needs besides the row: results of the last runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Note {
    /// A plan waits for review.
    pub review: Option<ReviewReason>,
    /// The last run failed, in one sentence.
    pub failed: Option<String>,
    /// The vault was backed up without being opened (it was locked).
    pub unverified: bool,
}
