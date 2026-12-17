//! The input contract of [`crate::observe`]: what a scan found and what it covered.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::identity::Identity;
use crate::kind::Kind;
use crate::model::{LockRef, Member};

/// Where an observation came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// The Explorer disk walk.
    Walk,
    /// Project discovery (developer roots, volume roots).
    Discovery,
    /// A re-check of known paths.
    Refresh,
    /// Lists already in memory (scan history, inventory); no I/O.
    Seed,
    /// A source written by a newer version.
    #[serde(other)]
    Other,
}

/// One subtree a scan walked, and whether it walked all of it.
///
/// `complete` must be false when the walk was capped, stopped, hit a limit, or could not read
/// any directory inside this subtree. A walker reports one record per subtree (for example per
/// top-level child of a volume root), so one unreadable folder only makes its own subtree
/// incomplete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Covered {
    /// The subtree root.
    pub root: PathBuf,
    /// When the walk of this subtree finished (unix seconds).
    #[serde(default)]
    pub finished_at: u64,
    /// Every directory below `root` was read.
    #[serde(default)]
    pub complete: bool,
    /// What walked it.
    #[serde(default = "default_source")]
    pub source: Source,
}

fn default_source() -> Source {
    Source::Other
}

/// The volume a project lives on: a serde mirror of the drive facts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeHint {
    /// Mount root: `E:\`, `/media/u/stick`, `/`.
    pub mount_root: PathBuf,
    /// Volume serial number, when known.
    #[serde(default)]
    pub serial: Option<u64>,
    /// Volume label.
    #[serde(default)]
    pub label: String,
    /// Removable, external or optical.
    #[serde(default)]
    pub removable: bool,
    /// A network share.
    #[serde(default)]
    pub network: bool,
}

impl VolumeHint {
    /// The same volume: same mount root, and the same serial when both are known.
    #[must_use]
    pub fn same_volume(&self, other: &Self) -> bool {
        crate::paths::same_path(&self.mount_root, &other.mount_root)
            && match (self.serial, other.serial) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// One project a scan found (see [`crate::enrich`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Canonical path of the project root.
    pub path: PathBuf,
    /// Display name; the folder name when `None`.
    pub name: Option<String>,
    /// Kinds of the root and its members.
    pub kinds: Vec<Kind>,
    /// Nested marker directories.
    pub members: Vec<Member>,
    /// More members existed than were kept.
    pub members_truncated: bool,
    /// Lockfile signatures.
    pub locks: Vec<LockRef>,
    /// Identity; `None` when it was not read (the stored one is kept).
    pub identity: Option<Identity>,
    /// Volume; `None` when it was not read (the stored one is kept).
    pub volume: Option<VolumeHint>,
    /// Path of the enclosing repository, for a nested repo.
    pub parent: Option<PathBuf>,
    /// From a list already in memory: registers an unknown path, never changes a known one.
    pub seed: bool,
}

/// Time rules of the state machine, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Missing this long with the volume mounted becomes Deleted.
    pub missing_days: u64,
    /// Deleted entries older than this are pruned unless pinned.
    pub deleted_retention_days: u64,
    /// A new project re-links a Missing one only within this many days of it going Missing.
    pub move_window_days: u64,
    /// The "Moved" badge lasts this long.
    pub moved_badge_days: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            missing_days: 30,
            deleted_retention_days: 90,
            move_window_days: 7,
            moved_badge_days: 30,
        }
    }
}

/// One batch of evidence for [`crate::observe`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observation {
    /// Unix seconds.
    pub now: u64,
    /// The subtrees this scan walked. Known projects below any of them are re-checked; a
    /// complete one also confirms Missing projects below it as Deleted.
    pub subtrees: Vec<Covered>,
    /// The projects it found.
    pub found: Vec<Found>,
    /// Re-check every known project that is not Deleted (the "refresh known paths" job).
    pub recheck_all: bool,
    /// Time rules.
    pub policy: Policy,
}
